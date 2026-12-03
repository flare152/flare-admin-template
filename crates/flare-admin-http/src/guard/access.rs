//! The access guard every route under `/api/v1/admin` passes: credential and realm, CSRF for a
//! cookie session, the row's permission, the mandatory password change, the audit reason of a
//! command, and the durable request audit record around the handler.
use crate::{
    error::ApiError,
    guard::audit_reason::AuditReason,
    host::AdminHost,
    iam::session::{self, Authenticated, Credential},
    route::{Access, Kind, Route},
};
use axum::{
    extract::{ConnectInfo, Request, State},
    http::HeaderMap,
    middleware::Next,
    response::{IntoResponse, Response},
};

pub use flare_admin_iam::api::Actor;

fn credential_bootstrap_allowed(method: &axum::http::Method, path: &str) -> bool {
    (matches!(*method, axum::http::Method::GET | axum::http::Method::PUT)
        && path == "/api/v1/admin/me")
        || (*method == axum::http::Method::POST && path == "/api/v1/admin/auth/logout")
        || (*method == axum::http::Method::GET && path == "/api/v1/admin/me/mfa")
        || (*method == axum::http::Method::POST && path == "/api/v1/admin/me/mfa/verify")
}

fn audit_store<S: AdminHost>(
    s: &S,
) -> flare_admin_audit::api::CommandHandler<flare_admin_audit::api::Postgres> {
    flare_admin_audit::api::CommandHandler(flare_admin_audit::api::Postgres {
        pool: s.pool().clone(),
    })
}

/// Host credential, cookie session or personal token, then the realm check: outside the shared
/// entry hosts the account must belong to the host's tenant.
pub async fn authenticate<S: AdminHost>(s: &S, h: &HeaderMap) -> Result<Authenticated, ApiError> {
    let authenticated = session::authenticate(s, h).await?;
    let host = crate::iam::auth::host(h)?;
    if s.deployment().mode == flare_admin_iam::api::AppMode::Single
        || !s.deployment().entry_hosts.contains(&host)
    {
        let realm = crate::iam::auth::login_domains(s)
            .realm(&host, s.deployment())
            .await?;
        if authenticated.actor.tenant_id.as_deref() != Some(&realm.tenant_id) {
            return Err(ApiError::forbidden());
        }
    }
    Ok(authenticated)
}

/// The request id: one proved by the host ([`AdminHost::request_correlation`]) or carried by a
/// host credential, never an arbitrary inbound header; otherwise a fresh one. Two proved ids that
/// disagree refuse the request.
fn request_id<S: AdminHost>(
    s: &S,
    req: &Request,
    authenticated: &Result<Authenticated, ApiError>,
) -> (String, Option<ApiError>) {
    let carried = match authenticated {
        Ok(Authenticated {
            credential: Credential::Host { request_id, .. },
            ..
        }) => request_id.clone(),
        _ => None,
    };
    let uri = req
        .uri()
        .path_and_query()
        .map(|v| v.as_str())
        .unwrap_or(req.uri().path());
    match s.request_correlation(req.headers(), req.method(), uri) {
        Ok(Some(id)) if carried.as_ref().is_none_or(|carried| carried == &id) => (id, None),
        Ok(None) => (
            carried.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            None,
        ),
        Ok(Some(_)) => (
            uuid::Uuid::new_v4().to_string(),
            Some(ApiError::bad("invalid request correlation proof")),
        ),
        Err(error) => (uuid::Uuid::new_v4().to_string(), Some(error)),
    }
}

pub async fn access<S: AdminHost>(
    State((s, route)): State<(S, Route<S>)>,
    mut req: Request,
    next: Next,
) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_owned();
    // The guard is mounted on its own row, so the row decides who may call it.
    let public = route.access == Access::Anonymous;
    // Public credential flows own their identity proof. An ambient cookie from
    // another staff account must neither authorize them nor poison their audit
    // correlation (e.g. opening an invitation while already signed in).
    let authenticated = if public {
        Err(ApiError::unauthorized())
    } else {
        authenticate(&s, req.headers()).await
    };
    let actor = authenticated
        .as_ref()
        .map(|a| a.actor.clone())
        .map_err(Clone::clone);
    let mut denial = None;
    let mut permission_code = None;
    if !public {
        match &actor {
            Err(e) => denial = Some(e.clone()),
            Ok(a) => {
                // A mutation carrying the staff cookie needs its double-submit CSRF nonce and a
                // same-origin browser, whatever credential authenticated it; a bare token
                // carries no ambient authority.
                if session::mutates(&method) {
                    let checked = match &authenticated {
                        Ok(Authenticated {
                            credential: Credential::Cookie { session },
                            ..
                        }) => session::require_csrf(req.headers(), session),
                        _ => session::require_cookie_csrf(&s, req.headers()).await,
                    };
                    if let Err(e) = checked {
                        denial = Some(e);
                    }
                }
                // Route ownership is code-only; IAM grants remain live DB checks.
                match route.access {
                    Access::Anonymous => denial = Some(ApiError::forbidden()),
                    Access::Session => {}
                    Access::Permission(code) => {
                        permission_code = Some(code.to_owned());
                        let permitted = session::permissions(&s, a)
                            .await
                            .is_ok_and(|permissions| permissions.iter().any(|p| p == code));
                        if !permitted {
                            denial = Some(ApiError::forbidden());
                        }
                    }
                }
                if a.must_change_password && !credential_bootstrap_allowed(&method, &path) {
                    denial = Some(
                        flare_admin_kernel::api::fault::Fault::new(
                            flare_admin_kernel::api::fault::FaultKind::Forbidden,
                            "error.auth.passwordChangeRequired",
                        )
                        .into(),
                    );
                }
                req.extensions_mut().insert(a.clone());
                if let Ok(authenticated) = &authenticated {
                    req.extensions_mut()
                        .insert(authenticated.credential.clone());
                }
            }
        }
    }
    let (request_id, refused) = request_id(&s, &req, &authenticated);
    if refused.is_some() {
        denial = refused;
    }
    req.extensions_mut().insert(RequestId(request_id.clone()));
    let mut reason = AuditReason::default();
    if denial.is_none() && !public && route.kind == Kind::Command {
        match AuditReason::from_headers(req.headers(), route.requires_audit_reason()) {
            Ok(validated) => {
                reason = validated;
                req.extensions_mut().insert(reason.clone());
            }
            Err(error) => denial = Some(error),
        }
    }
    let start = std::time::Instant::now();
    let audit = method != axum::http::Method::GET && method != axum::http::Method::HEAD;
    if audit {
        let a = actor.as_ref().ok();
        let peer = req
            .extensions()
            .get::<ConnectInfo<std::net::SocketAddr>>()
            .map(|v| v.0);
        let ip = s
            .trusted_proxies()
            .client_ip(req.headers(), peer)
            .map(|ip| ip.to_string())
            .unwrap_or_default();
        // Reserve a durable pending record before dispatch. Never store passwords or request bodies.
        let saved = audit_store(&s)
            .reserve(flare_admin_audit::api::Operation {
                request_id: request_id.clone(),
                tenant_id: a.and_then(|v| v.tenant_id.clone()),
                actor_id: a.map(|v| v.id.clone()),
                actor_name: a.map(|v| v.name.clone()).unwrap_or("anonymous".into()),
                method: method.to_string(),
                path: path.clone(),
                ip,
            })
            .await;
        if let Err(e) = saved {
            return ApiError::from(e).into_response();
        }
    }
    let mut response = flare_admin_audit::api::request_scope(request_id.clone(), async {
        if let Some(e) = denial {
            e.into_response()
        } else if audit
            && !public
            && let Ok(a) = &actor
        {
            flare_admin_audit::api::WriteContext {
                request_id: request_id.clone(),
                actor_id: a.id.clone(),
                actor_tenant: a.tenant_id.clone(),
                permission: permission_code,
                reason: reason.text().map(str::to_owned),
            }
            .run(next.run(req))
            .await
        } else {
            next.run(req).await
        }
    })
    .await;
    if audit {
        let result_actor = response
            .extensions()
            .get::<Actor>()
            .or_else(|| actor.as_ref().ok());
        // Handlers acting on another tenant name it so the operation is attributed to it.
        let target_tenant = response
            .extensions()
            .get::<AuditTenant>()
            .map(|t| t.0.clone())
            .or_else(|| result_actor.and_then(|a| a.tenant_id.clone()));
        if let Err(e) = audit_store(&s)
            .complete(flare_admin_audit::api::Completion {
                request_id: request_id.clone(),
                status: response.status().as_u16() as i32,
                duration_ms: start.elapsed().as_millis() as i64,
                actor_id: result_actor.map(|a| a.id.clone()),
                actor_name: result_actor.map(|a| a.name.clone()),
                tenant_id: target_tenant,
            })
            .await
        {
            tracing::error!(%request_id,error=%e,"audit result pending reconciliation");
        }
    }
    response.headers_mut().insert(
        "x-request-id",
        axum::http::HeaderValue::from_str(&request_id)
            .unwrap_or_else(|_| axum::http::HeaderValue::from_static("invalid")),
    );
    response
}

/// Request extension: the audit request id, reused as the data-plane `Idempotency-Key`.
#[derive(Clone, Debug)]
pub struct RequestId(pub String);

/// Response extension set by handlers whose audit row must name the target tenant.
#[derive(Clone, Debug)]
pub struct AuditTenant(pub String);

#[cfg(test)]
mod password_gate_tests {
    use super::*;
    use axum::http::Method;

    #[test]
    fn mandatory_change_only_admits_exact_profile_and_logout_routes() {
        for (method, path) in [
            (Method::GET, "/api/v1/admin/me"),
            (Method::PUT, "/api/v1/admin/me"),
            (Method::POST, "/api/v1/admin/auth/logout"),
        ] {
            assert!(credential_bootstrap_allowed(&method, path));
        }
        for path in [
            "/api/v1/admin/me/navigation",
            "/api/v1/admin/me/permissions",
            "/api/v1/admin/me/announcements",
            "/api/v1/admin/me/",
            "/api/v1/admin/resources/1/workspace",
            "/api/v1/admin/rbac/employees",
        ] {
            for method in [Method::GET, Method::POST, Method::PUT, Method::DELETE] {
                assert!(!credential_bootstrap_allowed(&method, path));
            }
        }
    }
}
