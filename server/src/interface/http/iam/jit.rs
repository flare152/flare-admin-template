//! No virtual JIT identity: normal session -> IAM owning request/binding UOW.
use crate::{
    AppState,
    error::{ApiError, ApiResult, ok},
    interface::http::guard::access::Actor,
    interface::http::iam::session::{self, Credential},
};
use flare_admin_iam::api::JitElevation;

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use flare_admin_iam::api::{BindingScope, JitDecision};
#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeQuery {
    pub tenant_id: Option<String>,
}
fn scope(q: ScopeQuery, a: &Actor) -> Result<BindingScope, ApiError> {
    let tenant = q.tenant_id.as_deref().or(a.tenant_id.as_deref());
    if a.tenant_id.is_some() && tenant != a.tenant_id.as_deref() {
        return Err(ApiError::forbidden());
    }
    tenant
        .map(BindingScope::tenant)
        .transpose()
        .map(|v| v.unwrap_or(BindingScope::Platform))
        .map_err(|_| ApiError::forbidden())
}
pub async fn mine(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Extension(c): Extension<Credential>,
) -> ApiResult {
    let sid = session::interactive_sid(&c)?;
    ok(serde_json::json!(
        session::bound_store(&s).list_jit(&a, &sid, None).await?
    ))
}
pub async fn options(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Extension(c): Extension<Credential>,
) -> ApiResult {
    let sid = session::interactive_sid(&c)?;
    ok(serde_json::json!(
        session::bound_store(&s).jit_options(&a, &sid).await?
    ))
}
pub async fn request(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Extension(c): Extension<Credential>,
    Json(input): Json<crate::interface::http::iam::dto::JitRequest>,
) -> ApiResult {
    let input: JitElevation = input.into();
    let sid = session::interactive_sid(&c)?;
    ok(session::bound_store(&s)
        .request_jit(&a, &sid, input)
        .await?)
}
pub async fn cancel(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Extension(c): Extension<Credential>,
    Path(id): Path<String>,
) -> ApiResult {
    let sid = session::interactive_sid(&c)?;
    session::bound_store(&s).cancel_jit(&a, &sid, &id).await?;
    ok(serde_json::json!("ok"))
}
pub async fn review(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Extension(c): Extension<Credential>,
    Query(q): Query<ScopeQuery>,
) -> ApiResult {
    let sid = session::interactive_sid(&c)?;
    ok(serde_json::json!(
        session::bound_store(&s)
            .list_jit(&a, &sid, Some(scope(q, &a)?))
            .await?
    ))
}
pub async fn decide(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Extension(c): Extension<Credential>,
    Path(id): Path<String>,
    Query(q): Query<ScopeQuery>,
    Json(input): Json<JitDecision>,
) -> ApiResult {
    let sid = session::interactive_sid(&c)?;
    ok(session::bound_store(&s)
        .decide_jit(&a, &sid, &scope(q, &a)?, &id, input)
        .await?)
}
