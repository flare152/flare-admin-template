//! Self-service MFA HTTP adapters. Secrets are explicit one-time/no-store output.
use crate::{
    error::{ApiError, ok},
    guard::access::Actor,
    host::AdminHost,
    iam::auth,
    iam::session::{self, Credential},
};
use axum::{
    Extension, Json,
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use zeroize::Zeroizing;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MfaCode {
    pub code: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MfaEnrollment {
    pub current_password: String,
    /// The app the employee binds: `google`, `microsoft` or `flare`.
    pub authenticator: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MfaDisable {
    pub current_password: String,
    pub code: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MfaLogin {
    pub challenge: String,
    pub code: String,
}

fn response(data: Value) -> Result<Response, ApiError> {
    let mut response = ok(data)?.into_response();
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    Ok(response)
}
pub async fn complete_login<S: AdminHost>(
    State(s): State<S>,
    headers: HeaderMap,
    Json(input): Json<MfaLogin>,
) -> Result<Response, ApiError> {
    session::require_login_origin(&headers)?;
    if headers.get_all("x-csrf-token").iter().count() != 1 {
        return Err(ApiError::forbidden());
    }
    let csrf = headers
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(ApiError::forbidden)?;
    let challenge = Zeroizing::new(input.challenge);
    let code = Zeroizing::new(input.code);
    let issued = session::bound_store(&s)
        .complete_mfa_login(&challenge, csrf, &auth::host(&headers)?, &code)
        .await?;
    let actor = session::store(&s)
        .authority(&issued.identity.sub, issued.identity.tenant_id.as_deref())
        .await?
        .actor(&issued.identity.sub, &s.iam_host().catalog);
    session::issued_login_response(&s, issued, actor).await
}
pub async fn status<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Extension(c): Extension<Credential>,
) -> Result<Response, ApiError> {
    let sid = session::interactive_sid(&c)?;
    response(
        serde_json::to_value(
            session::bound_store(&s)
                .mfa_status(&a.id, a.tenant_id.as_deref(), &sid)
                .await?,
        )
        .map_err(|_| ApiError::bad("MFA状态不可用"))?,
    )
}
pub async fn enroll<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Extension(c): Extension<Credential>,
    Json(input): Json<MfaEnrollment>,
) -> Result<Response, ApiError> {
    let sid = session::interactive_sid(&c)?;
    let password = Zeroizing::new(input.current_password);
    let authenticator = flare_admin_iam::api::Authenticator::parse(&input.authenticator)
        .map_err(|_| ApiError::bad("不支持的验证器"))?;
    let result = session::bound_store(&s)
        .begin_mfa_enrollment(
            &a.id,
            a.tenant_id.as_deref(),
            &sid,
            &password,
            authenticator,
        )
        .await?;
    result
        .uri
        .expose_once(|uri| response(json!({"provisioning_uri":uri,"expires_at":result.expires_at})))
}
pub async fn confirm<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Extension(c): Extension<Credential>,
    Json(input): Json<MfaCode>,
) -> Result<Response, ApiError> {
    let sid = session::interactive_sid(&c)?;
    let code = Zeroizing::new(input.code);
    let result = session::bound_store(&s)
        .confirm_mfa_enrollment(&a.id, a.tenant_id.as_deref(), &sid, &code)
        .await?;
    response(json!({"enabled":true,"recovery_codes":result.codes.as_slice()}))
}
pub async fn verify<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Extension(c): Extension<Credential>,
    Json(input): Json<MfaCode>,
) -> Result<Response, ApiError> {
    let sid = session::interactive_sid(&c)?;
    let code = Zeroizing::new(input.code);
    session::bound_store(&s)
        .verify_mfa(&a.id, a.tenant_id.as_deref(), &sid, &code)
        .await?;
    status(State(s), Extension(a), Extension(c)).await
}
pub async fn disable<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Extension(c): Extension<Credential>,
    Json(input): Json<MfaDisable>,
) -> Result<Response, ApiError> {
    let sid = session::interactive_sid(&c)?;
    let password = Zeroizing::new(input.current_password);
    let code = Zeroizing::new(input.code);
    session::bound_store(&s)
        .disable_mfa(&a.id, a.tenant_id.as_deref(), &sid, &password, &code)
        .await?;
    response(json!({"enabled":false}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mfa_dtos_reject_claimed_subjects_and_freshness() {
        assert!(
            serde_json::from_value::<MfaLogin>(
                json!({"challenge":"nonce","code":"123456","subject":"other"})
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<MfaCode>(json!({"code":"123456","verified_until":9999}))
                .is_err()
        );
        assert!(
            serde_json::from_value::<MfaDisable>(
                json!({"current_password":"x","code":"123456","tenant_id":"other"})
            )
            .is_err()
        );
    }
    #[test]
    fn interactive_sid_refuses_a_personal_token() {
        assert!(session::interactive_sid(&Credential::PersonalToken { id: "pat".into() }).is_err());
    }
}
