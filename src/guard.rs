use crate::{AppState, auth::bearer, error::ApiError};
use axum::{
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use iam_rbac_axum::route_policy::{MatchedRoutePermission, match_required_permission};

pub use flare_identity::domain::Actor;
pub async fn authenticate(s: &AppState, h: &HeaderMap) -> Result<Actor, ApiError> {
    let actor = crate::auth::queries(s).authenticate(&bearer(h)?).await?;
    let host = crate::auth::host(h)?;
    if s.deployment.mode == flare_settings::domain::AppMode::Single
        || !s.deployment.entry_hosts.contains(&host)
    {
        let realm = crate::auth::settings(s).realm(&host, &s.deployment).await?;
        if actor.tenant_id.as_deref() != Some(&realm.tenant_id) {
            return Err(ApiError::forbidden());
        }
    }
    Ok(actor)
}
pub async fn access(State(s): State<AppState>, mut req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_owned();
    let public = method == axum::http::Method::POST
        && matches!(
            path.as_str(),
            "/api/v1/admin/rbac/auth/login"
                | "/api/v1/admin/rbac/auth/refresh"
                | "/api/v1/admin/auth/captcha"
        )
        || (method == axum::http::Method::GET && path == "/api/v1/admin/auth/options");
    let actor = authenticate(&s, req.headers()).await;
    let mut denial = None;
    if !public {
        match &actor {
            Err(e) => denial = Some(ApiError(e.0, e.1.clone())),
            Ok(a) => {
                match iam_rbac_sqlx::load_http_route_policies(&s.pool).await {
                    Err(_) => {
                        denial = Some(ApiError(
                            StatusCode::SERVICE_UNAVAILABLE,
                            "权限策略暂不可用".into(),
                        ))
                    }
                    Ok(policies) => {
                        let matched = policies.iter().any(|p| {
                            (p.method == "*" || p.method.eq_ignore_ascii_case(method.as_str()))
                                && iam_rbac_axum::http_route_path_matches(&path, &p.path_pattern)
                        });
                        if !matched {
                            denial = Some(ApiError::forbidden());
                        } else if let Some(permission) =
                            match_required_permission(&method, &path, &policies)
                        {
                            let code = match permission {
                                Ok(MatchedRoutePermission::PermissionCode(c)) => Some(c),
                                Ok(MatchedRoutePermission::ObjAct(o, a)) => {
                                    Some(format!("{o}:{a}"))
                                }
                                Err(_) => None,
                            };
                            if let Some(code) = code {
                                if let Some(t) = &a.tenant_id
                                    && s.iam()
                                        .queries()
                                        .ensure_permission_by_code(t, &a.id, &code)
                                        .await
                                        .is_err()
                                {
                                    denial = Some(ApiError::forbidden());
                                }
                            } else {
                                denial = Some(ApiError::forbidden());
                            }
                        }
                    }
                }
                if s.deployment.mode == flare_settings::domain::AppMode::Single
                    && path.starts_with("/api/v1/admin/rbac/tenants")
                {
                    denial = Some(ApiError::forbidden());
                }
                req.extensions_mut().insert(a.clone());
            }
        }
    }
    let request_id = uuid::Uuid::new_v4().to_string();
    let start = std::time::Instant::now();
    let audit = method != axum::http::Method::GET && method != axum::http::Method::HEAD;
    if audit {
        let a = actor.as_ref().ok();
        let ip = req
            .extensions()
            .get::<ConnectInfo<std::net::SocketAddr>>()
            .map(|v| v.0.ip().to_string())
            .unwrap_or_default();
        // Reserve a durable pending record before dispatch. Never store passwords or request bodies.
        let saved = flare_audit::application::commands::CommandHandler(
            flare_audit::infrastructure::Postgres {
                pool: s.pool.clone(),
            },
        )
        .reserve(flare_audit::domain::Operation {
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
    let mut response = if let Some(e) = denial {
        e.into_response()
    } else {
        next.run(req).await
    };
    if audit {
        let result_actor = response
            .extensions()
            .get::<Actor>()
            .or_else(|| actor.as_ref().ok());
        if let Err(e) = flare_audit::application::commands::CommandHandler(
            flare_audit::infrastructure::Postgres {
                pool: s.pool.clone(),
            },
        )
        .complete(flare_audit::domain::Completion {
            request_id: request_id.clone(),
            status: response.status().as_u16() as i32,
            duration_ms: start.elapsed().as_millis() as i64,
            actor_id: result_actor.map(|a| a.id.clone()),
            actor_name: result_actor.map(|a| a.name.clone()),
            tenant_id: result_actor.and_then(|a| a.tenant_id.clone()),
        })
        .await
        {
            tracing::error!(%request_id,error=%e,"audit result pending reconciliation");
        }
    }
    response
        .headers_mut()
        .insert("x-request-id", request_id.parse().unwrap());
    response
}
pub async fn normalize_error(req: Request, next: Next) -> Response {
    let response = next.run(req).await;
    if (response.status().is_client_error() || response.status().is_server_error())
        && !response
            .headers()
            .get("content-type")
            .is_some_and(|h| h.to_str().unwrap_or("").contains("application/json"))
    {
        let status = response.status();
        let headers = response.headers().clone();
        let mut out = ApiError(
            status,
            status.canonical_reason().unwrap_or("Request failed").into(),
        )
        .into_response();
        if let Some(v) = headers.get("x-request-id") {
            out.headers_mut().insert("x-request-id", v.clone());
        }
        return out;
    }
    response
}
