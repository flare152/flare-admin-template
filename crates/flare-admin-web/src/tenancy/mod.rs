//! Tenant transport only; the tenancy context owns authorization and the complete UOW.
pub mod dto;

use crate::PlatformHost;
use crate::tenancy::dto::{CreateTenantRequest, UpdateTenantPatch};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
    http::HeaderMap,
};
use flare_admin_http::{
    Actor, ApiError, ApiResult, guard::access, guard::audit_reason::AuditReason, ok,
};
use flare_admin_tenancy::api::{Postgres, TenantCommandHandler, TenantQueryHandler};
use serde::Deserialize;
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    keyword: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}
async fn context<S: PlatformHost>(s: &S, h: &HeaderMap) -> Result<(Postgres, Actor), ApiError> {
    Ok((s.tenants(), access::authenticate(s, h).await?.actor))
}
fn key(h: &HeaderMap) -> Result<&str, ApiError> {
    h.get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ApiError::bad("Idempotency-Key required"))
}
pub async fn tenants<S: PlatformHost>(
    State(s): State<S>,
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
pub async fn tenant<S: PlatformHost>(
    State(s): State<S>,
    h: HeaderMap,
    Path(tenant): Path<String>,
) -> ApiResult {
    let (store, actor) = context(&s, &h).await?;
    ok(TenantQueryHandler(store).get(&actor, &tenant).await?)
}
pub async fn create_tenant<S: PlatformHost>(
    State(s): State<S>,
    h: HeaderMap,
    Json(input): Json<CreateTenantRequest>,
) -> ApiResult {
    let (store, actor) = context(&s, &h).await?;
    ok(TenantCommandHandler(store)
        .create(&actor, key(&h)?, input.into())
        .await?)
}
pub async fn update_tenant<S: PlatformHost>(
    State(s): State<S>,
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
