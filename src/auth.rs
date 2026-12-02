use crate::{
    AppState,
    error::{ApiError, ApiResult, ok},
    guard::Actor,
};
use axum::{
    Json,
    extract::{ConnectInfo, Extension, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use flare_admin_iam::{
    application::{commands::identity::CommandHandler, queries::identity::QueryHandler},
    domain::identity::{Login, LoginPolicy, Profile},
    infrastructure::identity::{Jwt, Postgres},
};
use serde_json::json;
pub fn bearer(h: &HeaderMap) -> Result<String, ApiError> {
    flare_admin_http::bearer_token_from_headers(h).map_err(|_| ApiError::unauthorized())
}
fn commands(
    s: &AppState,
) -> CommandHandler<Postgres, Postgres, Jwt, flare_admin_iam::infrastructure::captcha::Captcha> {
    CommandHandler {
        repository: Postgres {
            pool: s.pool.clone(),
        },
        read: Postgres {
            pool: s.pool.clone(),
        },
        tokens: Jwt(s.jwt.clone()),
        captcha: s.captcha.clone(),
    }
}
pub fn queries(s: &AppState) -> QueryHandler<Postgres, Jwt> {
    QueryHandler {
        read: Postgres {
            pool: s.pool.clone(),
        },
        tokens: Jwt(s.jwt.clone()),
    }
}
pub async fn login(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<Login>,
) -> Result<Response, ApiError> {
    let (policy, _) = login_policy(&s, &headers).await?;
    let result = commands(&s).login(b, policy).await?;
    let mut response =
        ok(json!({"access_token":result.token,"token_type":"Bearer","expires_in":3600}))?
            .into_response();
    response.extensions_mut().insert(result.actor);
    Ok(response)
}
pub async fn refresh(State(s): State<AppState>, headers: HeaderMap) -> ApiResult {
    crate::guard::authenticate(&s, &headers).await?;
    let token = commands(&s).refresh(&bearer(&headers)?).await?;
    ok(json!({"access_token":token,"token_type":"Bearer","expires_in":3600}))
}
pub async fn logout(State(s): State<AppState>, headers: HeaderMap) -> ApiResult {
    commands(&s).logout(&bearer(&headers)?).await?;
    ok(json!("ok"))
}
pub async fn me(State(s): State<AppState>, Extension(a): Extension<Actor>) -> ApiResult {
    let mut profile = serde_json::to_value(queries(&s).profile(&a).await?)
        .map_err(|_| ApiError::bad("资料序列化失败"))?;
    profile["app_mode"] = json!(s.deployment.mode);
    let effective = settings(&s).get(a.tenant_id.as_deref()).await?.effective;
    profile["site_name"] = json!(effective.site_name);
    profile["site_name_i18n"] = json!(effective.site_name_i18n);
    ok(profile)
}
pub async fn update_me(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Json(b): Json<Profile>,
) -> ApiResult {
    commands(&s).update_profile(&a, b).await?;
    me(State(s), Extension(a)).await
}

pub fn settings(
    s: &AppState,
) -> flare_admin_settings::application::queries::QueryHandler<
    flare_admin_settings::infrastructure::Postgres,
> {
    flare_admin_settings::application::queries::QueryHandler(
        flare_admin_settings::infrastructure::Postgres {
            pool: s.pool.clone(),
        },
    )
}
pub fn host(h: &HeaderMap) -> Result<String, ApiError> {
    let raw = h
        .get("host")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ApiError::bad("缺少访问域名"))?;
    let authority: axum::http::uri::Authority =
        raw.parse().map_err(|_| ApiError::bad("访问域名无效"))?;
    Ok(flare_admin_settings::domain::normalize_host(
        authority.host(),
    )?)
}
async fn login_policy(
    s: &AppState,
    h: &HeaderMap,
) -> Result<(LoginPolicy, flare_admin_settings::domain::Effective), ApiError> {
    let host = host(h)?;
    let allow_platform = s.deployment.mode == flare_admin_settings::domain::AppMode::Multi
        && s.deployment.entry_hosts.contains(&host);
    let realm = match settings(s).realm(&host, &s.deployment).await {
        Ok(realm) => realm,
        Err(flare_admin_kernel::Error::Forbidden) if allow_platform => {
            // A disabled default workspace must not lock platform operators out of recovery.
            let effective = settings(s).get(None).await?.effective;
            return Ok((
                LoginPolicy {
                    tenant_id: None,
                    tenant_code: None,
                    allow_platform: true,
                    captcha_enabled: effective.captcha_enabled,
                },
                effective,
            ));
        }
        Err(error) => return Err(error.into()),
    };
    let mut effective = settings(s).get(Some(&realm.tenant_id)).await?.effective;
    // The shared entry must satisfy both accepted account scopes before credentials are checked.
    if allow_platform {
        effective.captcha_enabled |= settings(s).get(None).await?.effective.captcha_enabled;
    }
    Ok((
        LoginPolicy {
            tenant_id: Some(realm.tenant_id),
            tenant_code: Some(realm.tenant_code),
            allow_platform,
            captcha_enabled: effective.captcha_enabled,
        },
        effective,
    ))
}
pub async fn options(State(s): State<AppState>, h: HeaderMap) -> Result<Response, ApiError> {
    let (_, effective) = login_policy(&s, &h).await?;
    let mut response = ok(json!({"mode":s.deployment.mode,"settings":effective}))?.into_response();
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    Ok(response)
}
pub async fn captcha(
    State(s): State<AppState>,
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    h: HeaderMap,
) -> Result<Response, ApiError> {
    let (policy, _) = login_policy(&s, &h).await?;
    let mut response = ok(commands(&s)
        .issue_captcha(policy, &peer.ip().to_string())
        .await?)?
    .into_response();
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    Ok(response)
}
