use crate::iam::session::Credential;
use crate::{
    error::{ApiError, ApiResult, ok},
    guard::access::Actor,
    host::{AdminHost, LoginSettings},
};
use axum::{
    Json,
    extract::{Extension, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use flare_admin_iam::api::{
    LoginPolicy, Postgres, Profile, StaffPreferences, handlers::CommandHandler,
    handlers::QueryHandler, login_domains,
};
use serde_json::{Value, json};
pub(crate) fn commands<S: AdminHost>(
    s: &S,
) -> CommandHandler<Postgres, Postgres, flare_admin_iam::api::Captcha> {
    CommandHandler {
        repository: Postgres {
            pool: s.pool().clone(),
            host: s.iam_host().clone(),
        },
        read: Postgres {
            pool: s.pool().clone(),
            host: s.iam_host().clone(),
        },
        captcha: s.captcha().clone(),
    }
}
pub fn queries<S: AdminHost>(s: &S) -> QueryHandler<Postgres> {
    QueryHandler {
        read: Postgres {
            pool: s.pool().clone(),
            host: s.iam_host().clone(),
        },
    }
}
/// Ends the cookie family (and its access token) that authenticated the request. A personal
/// token is revoked through `/me/tokens/{id}`, never here; a host credential has no cookie
/// family of its own, so it ends none (any cookie riding along may belong to someone else).
pub async fn logout<S: AdminHost>(
    State(s): State<S>,
    Extension(credential): Extension<Credential>,
) -> Result<Response, ApiError> {
    match credential {
        Credential::Cookie { session } => crate::iam::session::logout_session(&s, &session).await,
        Credential::PersonalToken { .. } => Err(ApiError::bad("个人令牌不能注销会话，请撤销令牌")),
        Credential::Host { .. } => Err(ApiError::forbidden()),
    }
}
pub async fn me<S: AdminHost>(State(s): State<S>, Extension(a): Extension<Actor>) -> ApiResult {
    ok(profile_payload(&s, &a).await?)
}
/// The `/me` document: IAM profile plus the deployment mode and the realm's site name.
pub(crate) async fn profile_payload<S: AdminHost>(s: &S, a: &Actor) -> Result<Value, ApiError> {
    let mut profile = serde_json::to_value(queries(s).profile(a).await?)
        .map_err(|_| ApiError::bad("error.profile.serialize"))?;
    profile["app_mode"] = json!(s.deployment().mode);
    let settings = s.login_settings(a.tenant_id.as_deref()).await?;
    profile["site_name"] = json!(settings.site_name);
    profile["site_name_i18n"] = json!(settings.site_name_i18n);
    Ok(profile)
}
pub async fn update_me<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Extension(credential): Extension<crate::iam::session::Credential>,
    Json(b): Json<Profile>,
) -> ApiResult {
    let sid = if b.password.as_ref().is_some_and(|p| !p.is_empty()) || b.email.is_some() {
        Some(crate::iam::session::interactive_sid(&credential)?)
    } else {
        None
    };
    crate::iam::session::bound_store(&s)
        .update_profile_in_session(&a, b, sid.as_deref())
        .await?;
    me(State(s), Extension(a)).await
}
/// Replaces the caller's own console preferences with the document sent (only changed keys).
pub async fn update_preferences<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Json(b): Json<StaffPreferences>,
) -> ApiResult {
    let saved = commands(&s).save_preferences(&a, b).await?;
    ok(serde_json::to_value(saved).map_err(|_| ApiError::bad("error.preferences.serialize"))?)
}

pub(crate) fn login_domains<S: AdminHost>(
    s: &S,
) -> login_domains::QueryHandler<login_domains::Postgres> {
    login_domains::QueryHandler(login_domains::Postgres {
        pool: s.pool().clone(),
    })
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
pub(crate) async fn login_policy<S: AdminHost>(
    s: &S,
    h: &HeaderMap,
) -> Result<(LoginPolicy, LoginSettings), ApiError> {
    let host = host(h)?;
    let allow_platform = s.deployment().mode == flare_admin_iam::api::AppMode::Multi
        && s.deployment().entry_hosts.contains(&host);
    let realm = match login_domains(s).realm(&host, s.deployment()).await {
        Ok(realm) => realm,
        Err(flare_admin_kernel::api::Error::Forbidden) if allow_platform => {
            // A disabled default workspace must not lock platform operators out of recovery.
            let effective = s.login_settings(None).await?;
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
    let mut effective = s.login_settings(Some(&realm.tenant_id)).await?;
    // The shared entry must satisfy both accepted account scopes before credentials are checked.
    if allow_platform {
        effective.captcha_enabled |= s.login_settings(None).await?.captcha_enabled;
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
pub async fn options<S: AdminHost>(State(s): State<S>, h: HeaderMap) -> Result<Response, ApiError> {
    let (_, effective) = login_policy(&s, &h).await?;
    let captcha = s.captcha().public_options(effective.captcha_enabled);
    let mut response = ok(json!({
        "mode": s.deployment().mode,
        "settings": effective,
        "captcha": captcha,
    }))?
    .into_response();
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    Ok(response)
}
