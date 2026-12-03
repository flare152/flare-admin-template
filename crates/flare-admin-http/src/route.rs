//! The one route table type (layout §3 C3, C8). Every Management route is a [`Route`] row:
//! method, path, handler, whether it is a command or a query, who may call it and the audit
//! reason, idempotency, cache and body-limit flags. [`router`] mounts the rows, the guard decides
//! on the row it was mounted with, and [`route_catalog`] exports the same rows for
//! `contracts/admin`; nothing else registers a route.
//!
//! Query routes run on the state over the read-only pool, so a query cannot write; command
//! routes, the guard and idempotency run on the state over the write pool.
use crate::host::AdminHost;
#[doc(hidden)]
pub use axum::routing::{MethodFilter, on};
use axum::{
    Router, extract::DefaultBodyLimit, http::HeaderValue, middleware, response::Response,
    routing::MethodRouter,
};
use serde_json::{Value, json};

/// Whether a route changes state. `GET` / `HEAD` are always queries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Command,
    Query,
}

/// Who may call a route under `/api/v1/admin`. Routes outside it are not guarded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// A credential flow that proves its own identity (login, MFA, password mail, options).
    Anonymous,
    /// Any authenticated staff member.
    Session,
    /// Staff holding this permission code.
    Permission(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    /// The operator must provide a stated reason before the command can run.
    AuditReasonRequired,
    /// The `Idempotency-Key` header is stored and deduplicated in the command store.
    Idempotent,
    /// A larger request body than the router default.
    BodyLimit(usize),
    /// The answer carries a credential or its metadata: `Cache-Control: no-store` on every
    /// response, refusals included.
    NoStore,
}

/// One row of the route table. Build rows with [`crate::routes!`], which keeps the handler's
/// method filter equal to `method`.
pub struct Route<S> {
    pub method: &'static str,
    pub path: &'static str,
    pub kind: Kind,
    pub access: Access,
    pub flags: &'static [Flag],
    pub handler: fn() -> MethodRouter<S>,
}

impl<S> Clone for Route<S> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<S> Copy for Route<S> {}

impl<S> Route<S> {
    pub fn guarded(&self) -> bool {
        self.path.starts_with("/api/v1/admin")
    }
    pub fn idempotent(&self) -> bool {
        self.flags.contains(&Flag::Idempotent)
    }
    pub fn requires_audit_reason(&self) -> bool {
        self.flags.contains(&Flag::AuditReasonRequired)
    }
}

/// The method filter of a table row; an unknown method fails at compile time in a const context.
pub const fn filter(method: &str) -> MethodFilter {
    match method.as_bytes() {
        b"GET" => MethodFilter::GET,
        b"POST" => MethodFilter::POST,
        b"PUT" => MethodFilter::PUT,
        b"PATCH" => MethodFilter::PATCH,
        b"DELETE" => MethodFilter::DELETE,
        _ => panic!("unsupported method in the route table"),
    }
}

/// Table rows: `METHOD "path" => handler, Command|Query, Anonymous|Session|Permission("code"), [flags];`.
/// A generic host handler names its state, `module::handler::<S>`.
#[macro_export]
macro_rules! routes {
    ($($method:ident $path:literal => $handler:path, $kind:ident, $access:ident $(($code:literal))?, [$($flag:ident $(($arg:expr))?),*];)*) => {
        vec![$($crate::route::Route {
            method: stringify!($method),
            path: $path,
            kind: $crate::route::Kind::$kind,
            access: $crate::route::Access::$access $(($code))?,
            flags: &[$($crate::route::Flag::$flag $(($arg))?),*],
            handler: || {
                const FILTER: $crate::route::MethodFilter = $crate::route::filter(stringify!($method));
                $crate::route::on(FILTER, $handler)
            },
        }),*]
    };
}

fn layered<S: AdminHost>(route: &Route<S>, write: &S) -> MethodRouter<S> {
    let mut method_router = (route.handler)();
    for flag in route.flags {
        method_router = match flag {
            Flag::AuditReasonRequired | Flag::NoStore => method_router,
            Flag::BodyLimit(bytes) => method_router.layer(DefaultBodyLimit::max(*bytes)),
            Flag::Idempotent => method_router.route_layer(middleware::from_fn_with_state(
                write.clone(),
                crate::guard::idempotency::idempotent::<S>,
            )),
        };
    }
    if route.guarded() {
        method_router = method_router.route_layer(middleware::from_fn_with_state(
            (write.clone(), *route),
            crate::guard::access::access::<S>,
        ));
    }
    if route.flags.contains(&Flag::NoStore) {
        method_router = method_router.layer(middleware::map_response(no_store));
    }
    method_router
}

async fn no_store(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert("cache-control", HeaderValue::from_static("no-store"));
    headers.insert("pragma", HeaderValue::from_static("no-cache"));
    response
}

/// The Management router: every row, queries on `read` (the state over the read-only pool),
/// commands on `write`. Two rows with the same method and path panic, as in axum.
pub fn router<S: AdminHost>(routes: &[Route<S>], write: S, read: S) -> Router {
    routes.iter().fold(Router::new(), |router, route| {
        let state = match route.kind {
            Kind::Query => read.clone(),
            Kind::Command => write.clone(),
        };
        router.route(route.path, layered(route, &write).with_state(state))
    })
}

/// The guarded rows that name who may call them, in table order, as the `routes` of
/// `contracts/admin/fragments/platform-routes.json`: the path is relative to `/api/v1/admin` with
/// `*` for a parameter.
pub fn route_catalog<S>(routes: &[Route<S>]) -> Value {
    routes
        .iter()
        .filter(|route| route.guarded() && route.access != Access::Anonymous)
        .map(|route| {
            let path: Vec<_> = route
                .path
                .trim_start_matches("/api/v1/admin")
                .split('/')
                .map(|segment| {
                    if segment.starts_with('{') {
                        "*"
                    } else {
                        segment
                    }
                })
                .collect();
            let (permission, bypass) = match route.access {
                Access::Permission(code) => (Some(code), false),
                _ => (None, true),
            };
            json!({
                "method":route.method,"path":path.join("/"),
                "permission":permission,"bypass":bypass,"public":false,
                "query":route.kind == Kind::Query,"idempotent":route.idempotent(),
                "write":route.kind == Kind::Command,
                "reason_required":route.requires_audit_reason(),
                "platform_only":false,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn handler() -> &'static str {
        "ok"
    }

    fn table() -> Vec<Route<()>> {
        crate::routes! {
            POST "/api/v1/admin/auth/session" => handler, Command, Anonymous, [];
            GET "/api/v1/admin/me" => handler, Query, Session, [];
            DELETE "/api/v1/admin/things/{id}" => handler, Command, Permission("admin:things:delete"), [AuditReasonRequired, Idempotent];
            GET "/api/v1/public/ping" => handler, Query, Anonymous, [];
            GET "/health/extra" => handler, Query, Session, [];
        }
    }

    #[test]
    fn route_catalog_exports_guarded_rows_in_table_order() {
        let catalog = route_catalog(&table());
        assert_eq!(
            catalog,
            json!([
                {"method":"GET","path":"/me","permission":null,"bypass":true,"public":false,
                 "query":true,"idempotent":false,"write":false,"reason_required":false,
                 "platform_only":false},
                {"method":"DELETE","path":"/things/*","permission":"admin:things:delete",
                 "bypass":false,"public":false,"query":false,"idempotent":true,"write":true,
                 "reason_required":true,"platform_only":false},
            ])
        );
    }

    #[test]
    fn route_catalog_of_only_anonymous_or_unguarded_rows_is_empty() {
        let rows: Vec<Route<()>> = crate::routes! {
            POST "/api/v1/admin/auth/session" => handler, Command, Anonymous, [];
            GET "/health/extra" => handler, Query, Permission("admin:x"), [];
        };
        assert_eq!(route_catalog(&rows), json!([]));
    }

    #[test]
    fn rows_keep_their_declared_flags() {
        let rows = table();
        assert!(rows[2].idempotent() && rows[2].requires_audit_reason());
        assert!(!rows[1].idempotent() && !rows[1].requires_audit_reason());
        assert!(!rows[3].guarded() && rows[1].guarded());
    }
}
