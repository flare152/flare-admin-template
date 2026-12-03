use crate::interface::http::iam::browser::{self, StaffCredentialSource};
use crate::{
    AppState,
    error::{ApiError, ApiResult, ok},
    interface::http::guard::access::Actor,
};
use axum::{
    Json,
    extract::{Extension, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use flare_admin_iam::api::{
    LoginPolicy, Postgres, Profile, handlers::CommandHandler, handlers::QueryHandler,
    staff_sessions::PAT_PREFIX,
};
use serde_json::{Value, json};
pub(crate) fn commands(
    s: &AppState,
) -> CommandHandler<Postgres, Postgres, flare_admin_iam::api::Captcha> {
    CommandHandler {
        repository: Postgres {
            pool: s.pool.clone(),
            host: s.iam.clone(),
        },
        read: Postgres {
            pool: s.pool.clone(),
            host: s.iam.clone(),
        },
        captcha: s.captcha.clone(),
    }
}
pub fn queries(s: &AppState) -> QueryHandler<Postgres> {
    QueryHandler {
        read: Postgres {
            pool: s.pool.clone(),
            host: s.iam.clone(),
        },
    }
}
/// Ends the cookie family (and its access token) that made the request. A personal token is
/// revoked through `/me/tokens/{id}`, never here.
pub async fn logout(State(s): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    let credentials =
        browser::parse_staff_credentials(&headers).map_err(|_| ApiError::unauthorized())?;
    match credentials.source() {
        StaffCredentialSource::Browser(cookies) => {
            crate::interface::http::iam::session::logout_cookie(&s, cookies).await
        }
        StaffCredentialSource::PatBearer(token) if token.starts_with(PAT_PREFIX) => {
            Err(ApiError::bad("个人令牌不能注销会话，请撤销令牌"))
        }
        StaffCredentialSource::PatBearer(_) | StaffCredentialSource::Anonymous => {
            Err(ApiError::unauthorized())
        }
    }
}
pub async fn me(State(s): State<AppState>, Extension(a): Extension<Actor>) -> ApiResult {
    ok(profile_payload(&s, &a).await?)
}
/// The `/me` document: IAM profile plus the deployment mode and the realm's site name.
pub(crate) async fn profile_payload(s: &AppState, a: &Actor) -> Result<Value, ApiError> {
    let mut profile = serde_json::to_value(queries(s).profile(a).await?)
        .map_err(|_| ApiError::bad("error.profile.serialize"))?;
    profile["app_mode"] = json!(s.deployment.mode);
    let effective = settings(s).get(a.tenant_id.as_deref()).await?.effective;
    profile["site_name"] = json!(effective.site_name);
    profile["site_name_i18n"] = json!(effective.site_name_i18n);
    Ok(profile)
}
pub async fn update_me(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Extension(credential): Extension<crate::interface::http::iam::session::Credential>,
    Json(b): Json<Profile>,
) -> ApiResult {
    let sid = if b.password.as_ref().is_some_and(|p| !p.is_empty()) || b.email.is_some() {
        Some(crate::interface::http::iam::session::interactive_sid(
            &credential,
        )?)
    } else {
        None
    };
    crate::interface::http::iam::session::bound_store(&s)
        .update_profile_in_session(&a, b, sid.as_deref())
        .await?;
    me(State(s), Extension(a)).await
}

pub fn settings(
    s: &AppState,
) -> flare_admin_settings::api::QueryHandler<flare_admin_settings::api::Postgres> {
    crate::bootstrap::wire::kernel::settings(s)
}
pub fn host(h: &HeaderMap) -> Result<String, ApiError> {
    let raw = h
        .get("host")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ApiError::bad("error.domain.required"))?;
    let authority: axum::http::uri::Authority = raw
        .parse()
        .map_err(|_| ApiError::bad("error.domain.host"))?;
    Ok(flare_admin_iam::api::normalize_host(authority.host())?)
}
pub(crate) async fn login_policy(
    s: &AppState,
    h: &HeaderMap,
) -> Result<(LoginPolicy, flare_admin_settings::api::Effective), ApiError> {
    let host = host(h)?;
    let allow_platform = s.deployment.mode == flare_admin_iam::api::AppMode::Multi
        && s.deployment.entry_hosts.contains(&host);
    let realm = match crate::bootstrap::wire::kernel::login_domains(s)
        .realm(&host, &s.deployment)
        .await
    {
        Ok(realm) => realm,
        Err(flare_admin_kernel::api::Error::Forbidden) if allow_platform => {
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
    let captcha = s.captcha.public_options(effective.captcha_enabled);
    let mut response = ok(json!({
        "mode": s.deployment.mode,
        "settings": effective,
        "captcha": captcha,
    }))?
    .into_response();
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    Ok(response)
}
