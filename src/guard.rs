use crate::{
    AppState,
    auth::{bearer, fingerprint},
    error::ApiError,
};
use axum::{
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use iam_rbac_axum::route_policy::{MatchedRoutePermission, match_required_permission};
use sqlx::Row;
#[derive(Clone, Debug)]
pub struct Actor {
    pub id: String,
    pub name: String,
    pub tenant_id: Option<String>,
    pub role: String,
}
impl Actor {
    pub fn tenant(&self) -> Result<&str, ApiError> {
        self.tenant_id
            .as_deref()
            .ok_or_else(|| ApiError::bad("请使用租户账号管理租户业务数据"))
    }
}
pub async fn authenticate(s: &AppState, h: &HeaderMap) -> Result<Actor, ApiError> {
    let token = bearer(h)?;
    let c = s
        .jwt
        .validate(&token)
        .map_err(|_| ApiError::unauthorized())?;
    let row=sqlx::query("SELECT e.username,e.tenant_id FROM sys_auth_sessions a JOIN iam_employees e ON e.id=a.user_id LEFT JOIN iam_tenants t ON t.id=e.tenant_id WHERE a.token_hash=$1 AND a.user_id=$2 AND a.expires_at>ms_now() AND e.is_active AND (e.tenant_id IS NULL OR t.is_active)").bind(fingerprint(&token)).bind(&c.sub).fetch_optional(&s.pool).await?.ok_or_else(ApiError::unauthorized)?;
    let tenant: Option<String> = row.get("tenant_id");
    if tenant != c.tenant_id || (tenant.is_none() && c.role != "super_admin") {
        return Err(ApiError::unauthorized());
    }
    Ok(Actor {
        id: c.sub,
        name: row.get("username"),
        tenant_id: tenant,
        role: c.role,
    })
}
pub async fn access(State(s): State<AppState>, mut req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_owned();
    let public = method == axum::http::Method::POST
        && matches!(
            path.as_str(),
            "/api/v1/admin/rbac/auth/login" | "/api/v1/admin/rbac/auth/refresh"
        );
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
        let saved=sqlx::query("INSERT INTO sys_operation_logs(request_id,tenant_id,actor_id,actor_name,method,path,ip,status,duration_ms) VALUES($1,$2,$3,$4,$5,$6,$7,0,0)").bind(&request_id).bind(a.and_then(|v|v.tenant_id.as_deref())).bind(a.map(|v|v.id.as_str())).bind(a.map(|v|v.name.as_str()).unwrap_or("anonymous")).bind(method.as_str()).bind(&path).bind(ip).execute(&s.pool).await;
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
        if let Err(e)=sqlx::query("UPDATE sys_operation_logs SET status=$2,duration_ms=$3,actor_id=COALESCE($4,actor_id),actor_name=COALESCE($5,actor_name),tenant_id=COALESCE($6,tenant_id) WHERE request_id=$1").bind(&request_id).bind(response.status().as_u16() as i32).bind(start.elapsed().as_millis() as i64).bind(result_actor.map(|a|a.id.as_str())).bind(result_actor.map(|a|a.name.as_str())).bind(result_actor.and_then(|a|a.tenant_id.as_deref())).execute(&s.pool).await { tracing::error!(%request_id,error=%e,"audit result pending reconciliation"); }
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
