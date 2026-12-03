use crate::iam::browser::{self, StaffCredentialSource};
use crate::{
    error::{ApiError, ApiResult, ok},
    guard::access::Actor,
    host::AdminHost,
};
use axum::{
    Json,
    extract::{Extension, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use flare_admin_iam::api::{
    LoginPolicy, Postgres, Profile, handlers::CommandHandler, handlers::QueryHandler,
    login_domains, staff_sessions::PAT_PREFIX,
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
/// Ends the cookie family (and its access token) that made the request. A personal token is
/// revoked through `/me/tokens/{id}`, never here.
pub async fn logout<S: AdminHost>(
    State(s): State<S>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let credentials =
        browser::parse_staff_credentials(&headers).map_err(|_| ApiError::unauthorized())?;
    match credentials.source() {
        StaffCredentialSource::Browser(cookies) => {
            crate::iam::session::logout_cookie(&s, cookies).await
        }
        StaffCredentialSource::PatBearer(token) if token.starts_with(PAT_PREFIX) => {
            Err(ApiError::bad("个人令牌不能注销会话，请撤销令牌"))
        }
        StaffCredentialSource::PatBearer(_) | StaffCredentialSource::Anonymous => {
            Err(ApiError::unauthorized())
        }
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
    profile["site_name"] = settings["site_name"].clone();
    profile["site_name_i18n"] = settings["site_name_i18n"].clone();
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

pub(crate) fn login_domains<S: AdminHost>(
    s: &S,
) -> login_domains::QueryHandler<login_domains::Postgres> {
    login_domains::QueryHandler(login_domains::Postgres {
        pool: s.pool().clone(),
    })
}
/// The host's `captcha_enabled` sign-in switch; a settings document without it is refused.
fn captcha_enabled(settings: &Value) -> Result<bool, ApiError> {
    settings["captcha_enabled"].as_bool().ok_or_else(|| {
        tracing::error!("host sign-in settings carry no boolean captcha_enabled");
        flare_admin_kernel::api::Error::Unavailable.into()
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
) -> Result<(LoginPolicy, Value), ApiError> {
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
                    captcha_enabled: captcha_enabled(&effective)?,
                },
                effective,
            ));
        }
        Err(error) => return Err(error.into()),
    };
    let mut effective = s.login_settings(Some(&realm.tenant_id)).await?;
    let mut captcha = captcha_enabled(&effective)?;
    // The shared entry must satisfy both accepted account scopes before credentials are checked.
    if allow_platform {
        captcha |= captcha_enabled(&s.login_settings(None).await?)?;
        effective["captcha_enabled"] = json!(captcha);
    }
    Ok((
        LoginPolicy {
            tenant_id: Some(realm.tenant_id),
            tenant_code: Some(realm.tenant_code),
            allow_platform,
            captcha_enabled: captcha,
        },
        effective,
    ))
}
pub async fn options<S: AdminHost>(State(s): State<S>, h: HeaderMap) -> Result<Response, ApiError> {
    let (_, effective) = login_policy(&s, &h).await?;
    let captcha = s.captcha().public_options(captcha_enabled(&effective)?);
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
