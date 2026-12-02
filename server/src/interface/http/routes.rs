//! The console's one route table (layout §3 C3, C8). Every Management route is declared here
//! once: method, path, handler, whether it is a command or a query, who may call it and the
//! audit reason, idempotency and body-limit flags. The axum router, the guard's permission decision and the
//! `contracts/admin` route catalog all read this table; nothing else registers a route.
//!
//! Query routes run on the read-only pool (the `platform_reader` login): their handlers get an
//! `AppState` whose `pool` is that pool, so a query cannot write. Command routes get the write pool.
//! Middleware (guard, idempotency) always gets the write state.
use crate::AppState;
use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::Method,
    middleware,
    routing::{MethodFilter, MethodRouter, on},
};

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
}

#[derive(Clone, Copy, Debug)]
pub struct Route {
    pub method: &'static str,
    pub path: &'static str,
    pub kind: Kind,
    pub access: Access,
    pub flags: &'static [Flag],
}

impl Route {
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

const fn filter(method: &str) -> MethodFilter {
    match method.as_bytes() {
        b"GET" => MethodFilter::GET,
        b"POST" => MethodFilter::POST,
        b"PUT" => MethodFilter::PUT,
        b"PATCH" => MethodFilter::PATCH,
        b"DELETE" => MethodFilter::DELETE,
        _ => panic!("unsupported method in the route table"),
    }
}

fn layered(
    route: &Route,
    method_router: MethodRouter<AppState>,
    write: &AppState,
) -> MethodRouter<AppState> {
    let mut method_router = method_router;
    for flag in route.flags {
        method_router = match flag {
            Flag::AuditReasonRequired => method_router,
            Flag::BodyLimit(bytes) => method_router.layer(DefaultBodyLimit::max(*bytes)),
            Flag::Idempotent => method_router.route_layer(middleware::from_fn_with_state(
                write.clone(),
                crate::interface::http::guard::idempotency::idempotent,
            )),
        };
    }
    if route.guarded() {
        method_router = method_router.route_layer(middleware::from_fn_with_state(
            write.clone(),
            crate::interface::http::guard::access::access,
        ));
    }
    method_router
}

macro_rules! table {
    ($($method:ident $path:literal => $handler:path, $kind:ident, $access:ident $(($code:literal))?, [$($flag:ident $(($arg:expr))?),*];)*) => {
        pub const ROUTES: &[Route] = &[$(Route {
            method: stringify!($method),
            path: $path,
            kind: Kind::$kind,
            access: Access::$access $(($code))?,
            flags: &[$(Flag::$flag $(($arg))?),*],
        }),*];

        /// The Management router: every row of [`ROUTES`], queries on `read` (the state over the
        /// read-only pool), commands on `write`.
        pub fn router(write: AppState, read: AppState) -> Router {
            let mut router = Router::new();
            let mut rows = ROUTES.iter();
            $({
                let route = rows.next().expect("route table rows");
                let method_router = layered(route, on(filter(stringify!($method)), $handler), &write);
                let state = match route.kind {
                    Kind::Query => read.clone(),
                    Kind::Command => write.clone(),
                };
                router = router.route($path, method_router.with_state(state));
            })*
            router
        }
    };
}

/// The row axum matched (`MatchedPath`) for a method.
pub fn matched(method: &Method, path: &str) -> Option<&'static Route> {
    ROUTES
        .iter()
        .find(|route| route.path == path && route.method == method.as_str())
}

/// The row a concrete request path falls on: literal segments win over `{param}` ones, as in axum.
pub fn find(method: &Method, path: &str) -> Option<&'static Route> {
    let segments: Vec<_> = path.split('/').collect();
    ROUTES
        .iter()
        .filter(|route| route.method == method.as_str())
        .filter_map(|route| {
            let pattern: Vec<_> = route.path.split('/').collect();
            (pattern.len() == segments.len()
                && pattern
                    .iter()
                    .zip(&segments)
                    .all(|(p, s)| p == s || (p.starts_with('{') && !s.is_empty())))
            .then(|| {
                (
                    pattern.iter().filter(|p| !p.starts_with('{')).count(),
                    route,
                )
            })
        })
        .max_by_key(|(literal, _)| *literal)
        .map(|(_, route)| route)
}

table! {
    // lib.rs
    POST "/api/v1/admin/auth/session" => crate::interface::http::iam::session::session_login, Command, Anonymous, [];
    POST "/api/v1/admin/auth/session/refresh" => crate::interface::http::iam::session::session_refresh, Command, Anonymous, [];
    POST "/api/v1/admin/auth/session/mfa" => crate::interface::http::iam::mfa::complete_login, Command, Anonymous, [];
    GET "/api/v1/admin/me/mfa" => crate::interface::http::iam::mfa::status, Query, Session, [];
    DELETE "/api/v1/admin/me/mfa" => crate::interface::http::iam::mfa::disable, Command, Session, [];
    POST "/api/v1/admin/me/mfa/enrollment" => crate::interface::http::iam::mfa::enroll, Command, Session, [];
    POST "/api/v1/admin/me/mfa/confirm" => crate::interface::http::iam::mfa::confirm, Command, Session, [];
    POST "/api/v1/admin/me/mfa/verify" => crate::interface::http::iam::mfa::verify, Command, Session, [];
    GET "/api/v1/admin/me/jit" => crate::interface::http::iam::jit::mine, Query, Session, [];
    POST "/api/v1/admin/me/jit" => crate::interface::http::iam::jit::request, Command, Session, [];
    DELETE "/api/v1/admin/me/jit/{id}" => crate::interface::http::iam::jit::cancel, Command, Session, [];
    GET "/api/v1/admin/me/jit/options" => crate::interface::http::iam::jit::options, Query, Session, [];
    POST "/api/v1/admin/auth/password/request" => crate::interface::http::iam::mail::request, Command, Anonymous, [];
    POST "/api/v1/admin/auth/password/complete" => crate::interface::http::iam::mail::complete, Command, Anonymous, [];
    POST "/api/v1/admin/rbac/employees/{id}/invitation" => crate::interface::http::iam::mail::invite, Command, Permission("admin:rbac:employees:password"), [];
    GET "/api/v1/admin/rbac/jit" => crate::interface::http::iam::jit::review, Query, Permission("admin:rbac:employees:assign_roles:manage"), [];
    POST "/api/v1/admin/rbac/jit/{id}/decision" => crate::interface::http::iam::jit::decide, Command, Permission("admin:rbac:employees:assign_roles:manage"), [];
    GET "/api/v1/admin/me/tokens" => crate::interface::http::iam::session::tokens_list, Query, Session, [];
    POST "/api/v1/admin/me/tokens" => crate::interface::http::iam::session::tokens_create, Command, Session, [];
    DELETE "/api/v1/admin/me/tokens/{id}" => crate::interface::http::iam::session::tokens_revoke, Command, Session, [];
    GET "/api/v1/admin/auth/options" => crate::interface::http::iam::auth::options, Query, Anonymous, [];
    POST "/api/v1/admin/auth/logout" => crate::interface::http::iam::auth::logout, Command, Session, [];
    GET "/api/v1/admin/me" => crate::interface::http::iam::auth::me, Query, Session, [];
    PUT "/api/v1/admin/me" => crate::interface::http::iam::auth::update_me, Command, Session, [];
    GET "/api/v1/admin/me/notices" => crate::interface::http::notices::mine, Query, Session, [];
    // modules/mod.rs
    GET "/api/v1/admin/system/settings" => crate::interface::http::settings::get, Query, Permission("admin:settings"), [];
    PUT "/api/v1/admin/system/settings" => crate::interface::http::settings::save, Command, Permission("admin:settings:update"), [];
    GET "/api/v1/admin/system/domains" => crate::interface::http::settings::domains, Query, Permission("admin:rbac:tenants:domains"), [];
    PUT "/api/v1/admin/system/domains" => crate::interface::http::settings::save_domains, Command, Permission("admin:rbac:tenants:domains"), [];
    GET "/api/v1/admin/system/jobs" => crate::interface::http::jobs::list, Query, Permission("admin:jobs"), [];
    POST "/api/v1/admin/system/jobs" => crate::interface::http::jobs::create, Command, Permission("admin:jobs:create"), [];
    PUT "/api/v1/admin/system/jobs/{id}" => crate::interface::http::jobs::update, Command, Permission("admin:jobs:update"), [];
    DELETE "/api/v1/admin/system/jobs/{id}" => crate::interface::http::jobs::delete, Command, Permission("admin:jobs:delete"), [];
    POST "/api/v1/admin/system/jobs/{id}/run" => crate::interface::http::jobs::trigger, Command, Permission("admin:jobs:run"), [];
    GET "/api/v1/admin/system/jobs/{id}/runs" => crate::interface::http::jobs::runs, Query, Permission("admin:jobs"), [];
    GET "/api/v1/admin/system/job-handlers" => crate::interface::http::jobs::handlers, Query, Permission("admin:jobs"), [];
    GET "/api/v1/admin/system/operation-logs" => crate::interface::http::audit::list, Query, Permission("admin:logs"), [];
    GET "/api/v1/admin/audit/requests" => crate::interface::http::audit::requests, Query, Permission("admin:logs"), [];
    GET "/api/v1/admin/audit/health" => crate::interface::http::audit::health, Query, Permission("admin:logs"), [];
    // modules/im/mod.rs
    GET "/api/v1/admin/notices" => crate::interface::http::notices::list, Query, Permission("admin:notices"), [];
    POST "/api/v1/admin/notices" => crate::interface::http::notices::create, Command, Permission("admin:notices:write"), [];
    GET "/api/v1/admin/notices/{id}" => crate::interface::http::notices::get, Query, Permission("admin:notices"), [];
    PUT "/api/v1/admin/notices/{id}" => crate::interface::http::notices::update, Command, Permission("admin:notices:write"), [];
    DELETE "/api/v1/admin/notices/{id}" => crate::interface::http::notices::delete, Command, Permission("admin:notices:write"), [AuditReasonRequired];
    // modules/im/plugins.rs
    // modules/access.rs
    // modules/release.rs
    // staff_management.rs
    GET "/api/v1/admin/me/permissions" => crate::interface::http::iam::management::my_permissions, Query, Session, [];
    GET "/api/v1/admin/permission-catalog" => crate::interface::http::iam::management::permission_catalog, Query, Permission("admin:rbac:roles"), [];
    GET "/api/v1/admin/rbac/employees" => crate::interface::http::iam::management::employees, Query, Permission("admin:rbac:employees"), [];
    POST "/api/v1/admin/rbac/employees" => crate::interface::http::iam::management::create_employee, Command, Permission("admin:rbac:employees:create"), [];
    GET "/api/v1/admin/rbac/employees/{id}" => crate::interface::http::iam::management::employee, Query, Permission("admin:rbac:employees"), [];
    PUT "/api/v1/admin/rbac/employees/{id}" => crate::interface::http::iam::management::update_employee, Command, Permission("admin:rbac:employees:update"), [];
    DELETE "/api/v1/admin/rbac/employees/{id}" => crate::interface::http::iam::management::delete_employee, Command, Permission("admin:rbac:employees:delete"), [AuditReasonRequired];
    POST "/api/v1/admin/rbac/employees/{id}/password" => crate::interface::http::iam::management::reset_password, Command, Permission("admin:rbac:employees:password"), [];
    POST "/api/v1/admin/rbac/employees/{id}/mfa/reset" => crate::interface::http::iam::management::reset_mfa, Command, Permission("admin:rbac:employees:password"), [AuditReasonRequired];
    GET "/api/v1/admin/rbac/employees/{id}/roles" => crate::interface::http::iam::management::bindings, Query, Permission("admin:rbac:employees:assign_roles"), [];
    POST "/api/v1/admin/rbac/employees/{id}/roles" => crate::interface::http::iam::management::grant_binding, Command, Permission("admin:rbac:employees:assign_roles:manage"), [];
    DELETE "/api/v1/admin/rbac/employees/{id}/roles" => crate::interface::http::iam::management::revoke_binding, Command, Permission("admin:rbac:employees:assign_roles:manage"), [];
    GET "/api/v1/admin/rbac/employees/{id}/permissions" => crate::interface::http::iam::management::subject_permissions, Query, Permission("admin:rbac:employees:assign_roles"), [];
    GET "/api/v1/admin/rbac/roles" => crate::interface::http::iam::management::roles, Query, Permission("admin:rbac:roles"), [];
    POST "/api/v1/admin/rbac/roles" => crate::interface::http::iam::management::create_role, Command, Permission("admin:rbac:roles:create"), [];
    GET "/api/v1/admin/rbac/roles/{id}" => crate::interface::http::iam::management::role, Query, Permission("admin:rbac:roles"), [];
    PUT "/api/v1/admin/rbac/roles/{id}" => crate::interface::http::iam::management::update_role, Command, Permission("admin:rbac:roles:update"), [];
    DELETE "/api/v1/admin/rbac/roles/{id}" => crate::interface::http::iam::management::delete_role, Command, Permission("admin:rbac:roles:delete"), [AuditReasonRequired];
    GET "/api/v1/admin/rbac/roles/{id}/permissions" => crate::interface::http::iam::management::role_permissions, Query, Permission("admin:rbac:roles:assign"), [];
    PUT "/api/v1/admin/rbac/roles/{id}/permissions" => crate::interface::http::iam::management::set_permissions, Command, Permission("admin:rbac:roles:assign"), [];
    // catalog_resources.rs
    GET "/api/v1/admin/tenants" => crate::interface::http::tenancy::tenants, Query, Permission("catalog:tenants:read"), [];
    POST "/api/v1/admin/tenants" => crate::interface::http::tenancy::create_tenant, Command, Permission("catalog:tenants:create"), [];
    GET "/api/v1/admin/tenants/{tenant}" => crate::interface::http::tenancy::tenant, Query, Permission("catalog:tenants:read"), [];
    PUT "/api/v1/admin/tenants/{tenant}" => crate::interface::http::tenancy::update_tenant, Command, Permission("catalog:tenants:update"), [];
    GET "/api/v1/admin/system/dictionary-categories" => crate::interface::http::dictionary::categories, Query, Permission("admin:dictionaries"), [];
    POST "/api/v1/admin/system/dictionary-categories" => crate::interface::http::dictionary::create_category, Command, Permission("admin:dictionaries:create"), [];
    PUT "/api/v1/admin/system/dictionary-categories/{id}" => crate::interface::http::dictionary::update_category, Command, Permission("admin:dictionaries:update"), [];
    DELETE "/api/v1/admin/system/dictionary-categories/{id}" => crate::interface::http::dictionary::delete_category, Command, Permission("admin:dictionaries:delete"), [];
    GET "/api/v1/admin/system/dictionary-options/{code}" => crate::interface::http::dictionary::options, Query, Session, [];
    GET "/api/v1/admin/system/dictionaries" => crate::interface::http::dictionary::list, Query, Permission("admin:dictionaries"), [];
    POST "/api/v1/admin/system/dictionaries" => crate::interface::http::dictionary::create, Command, Permission("admin:dictionaries:create"), [];
    GET "/api/v1/admin/system/dictionaries/{id}" => crate::interface::http::dictionary::detail, Query, Permission("admin:dictionaries"), [];
    PUT "/api/v1/admin/system/dictionaries/{id}" => crate::interface::http::dictionary::update, Command, Permission("admin:dictionaries:update"), [];
    DELETE "/api/v1/admin/system/dictionaries/{id}" => crate::interface::http::dictionary::delete, Command, Permission("admin:dictionaries:delete"), [];
    GET "/api/v1/admin/system/dictionaries/by-code/{code}" => crate::interface::http::dictionary::by_code, Query, Permission("admin:dictionaries"), [];
    GET "/api/v1/admin/system/files" => crate::interface::http::files::list, Query, Permission("admin:files"), [];
    POST "/api/v1/admin/system/files" => crate::interface::http::files::upload, Command, Permission("admin:files:upload"), [BodyLimit(11 * 1024 * 1024)];
    PUT "/api/v1/admin/system/files/{id}" => crate::interface::http::files::rename, Command, Permission("admin:files:update"), [];
    DELETE "/api/v1/admin/system/files/{id}" => crate::interface::http::files::delete, Command, Permission("admin:files:delete"), [];
    GET "/api/v1/admin/system/files/{id}/download" => crate::interface::http::files::download, Query, Permission("admin:files:download"), [];
    GET "/api/v1/admin/system/assets" => crate::interface::http::asset::list, Query, Permission("admin:assets"), [];
    POST "/api/v1/admin/system/assets" => crate::interface::http::asset::create, Command, Permission("admin:assets:create"), [];
    GET "/api/v1/admin/system/assets/{id}" => crate::interface::http::asset::detail, Query, Permission("admin:assets"), [];
    PUT "/api/v1/admin/system/assets/{id}" => crate::interface::http::asset::update, Command, Permission("admin:assets:update"), [];
    DELETE "/api/v1/admin/system/assets/{id}" => crate::interface::http::asset::delete, Command, Permission("admin:assets:delete"), [];
}
