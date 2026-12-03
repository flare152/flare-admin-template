//! Normal IAM owner, public explicit-origin recovery and authenticated invitation.
use crate::{
    error::{ApiError, ApiResult, ok},
    guard::access::Actor,
    guard::client_ip::ClientIp,
    host::AdminHost,
    iam::auth,
    iam::session,
};
use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use flare_admin_iam::api::StaffMail;
use zeroize::Zeroizing;
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestReset {
    pub username: String,
    pub email: String,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Complete {
    pub token: String,
    pub password: String,
}
pub fn owner<S: AdminHost>(s: &S) -> Result<StaffMail, ApiError> {
    Ok(StaffMail::new(
        s.pool().clone(),
        s.staff_keys().projection_keys.clone(),
        std::sync::Arc::new(flare_admin_iam::api::RoleChangeOutbox),
        s.staff_keys().mail.clone().ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                "员工邮件未配置",
            )
        })?,
    ))
}
fn accepted() -> Result<Response, ApiError> {
    let mut response = ok(serde_json::json!({"accepted":true}))?.into_response();
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    Ok(response)
}
pub async fn request<S: AdminHost>(
    State(s): State<S>,
    ip: ClientIp,
    headers: HeaderMap,
    Json(input): Json<RequestReset>,
) -> Result<Response, ApiError> {
    session::require_login_origin(&headers)?;
    let (policy, _) = auth::login_policy(&s, &headers).await?;
    owner(&s)?
        .request_reset(
            &policy,
            &auth::host(&headers)?,
            &ip.0,
            &input.username,
            &input.email,
        )
        .await?;
    accepted()
}
pub async fn complete<S: AdminHost>(
    State(s): State<S>,
    headers: HeaderMap,
    Json(input): Json<Complete>,
) -> Result<Response, ApiError> {
    session::require_login_origin(&headers)?;
    let (policy, _) = auth::login_policy(&s, &headers).await?;
    let token = Zeroizing::new(input.token);
    let password = Zeroizing::new(input.password);
    owner(&s)?
        .complete(&policy, &auth::host(&headers)?, &token, &password)
        .await?;
    accepted()
}
pub async fn invite<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Extension(c): Extension<session::Credential>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<crate::iam::jit::ScopeQuery>,
) -> ApiResult {
    let sid = session::interactive_sid(&c)?;
    let tenant = q.tenant_id.as_deref().or(a.tenant_id.as_deref());
    if a.tenant_id.is_some() && tenant != a.tenant_id.as_deref() {
        return Err(ApiError::forbidden());
    }
    let target = tenant
        .map(flare_admin_iam::api::BindingScope::tenant)
        .transpose()?
        .unwrap_or(flare_admin_iam::api::BindingScope::Platform);
    let (policy, _) = auth::login_policy(&s, &headers).await?;
    owner(&s)?
        .invite(&a, &sid, &target, &id, &policy, &auth::host(&headers)?)
        .await?;
    ok(serde_json::json!({"accepted":true}))
}
