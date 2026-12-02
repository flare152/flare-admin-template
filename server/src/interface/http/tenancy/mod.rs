//! Tenant transport only; the tenancy context owns authorization and the complete UOW.
pub mod dto;

use crate::interface::http::tenancy::dto::{CreateTenantRequest, UpdateTenantPatch};
use crate::{
    AppState,
    error::{ApiError, ApiResult, ok},
    interface::http::guard::access::{self, Actor},
    interface::http::guard::audit_reason::AuditReason,
};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
    http::HeaderMap,
};
use flare_admin_tenancy::api::{Postgres, TenantCommandHandler, TenantQueryHandler};
use serde::Deserialize;
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    keyword: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}
async fn context(s: &AppState, h: &HeaderMap) -> Result<(Postgres, Actor), ApiError> {
    Ok((s.tenants(), access::authenticate(s, h).await?.actor))
}
fn key(h: &HeaderMap) -> Result<&str, ApiError> {
    h.get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ApiError::bad("Idempotency-Key required"))
}
pub(crate) async fn tenants(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<Page>,
) -> ApiResult {
    let (store, actor) = context(&s, &h).await?;
    ok(TenantQueryHandler(store)
        .list(
            &actor,
            q.keyword.as_deref().unwrap_or(""),
            q.limit.unwrap_or(100),
            q.offset.unwrap_or(0),
        )
        .await?)
}
pub(crate) async fn tenant(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(tenant): Path<String>,
) -> ApiResult {
    let (store, actor) = context(&s, &h).await?;
    ok(TenantQueryHandler(store).get(&actor, &tenant).await?)
}
pub(crate) async fn create_tenant(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<CreateTenantRequest>,
) -> ApiResult {
    let (store, actor) = context(&s, &h).await?;
    ok(TenantCommandHandler(store)
        .create(&actor, key(&h)?, input.into())
        .await?)
}
pub(crate) async fn update_tenant(
    State(s): State<AppState>,
    h: HeaderMap,
    Extension(reason): Extension<AuditReason>,
    Path(tenant): Path<String>,
    Json(input): Json<UpdateTenantPatch>,
) -> ApiResult {
    let (store, actor) = context(&s, &h).await?;
    if input.is_active == Some(false) {
        reason.require()?;
    }
    ok(TenantCommandHandler(store)
        .update(&actor, &tenant, input.into())
        .await?)
}
