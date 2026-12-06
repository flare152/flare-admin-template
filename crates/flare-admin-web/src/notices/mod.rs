//! Platform announcements (platform-only CRUD) and the per-account banner feed.
pub mod dto;
use crate::PlatformHost;
use flare_admin_http::{Actor, ApiError, ApiResult, ok};
use flare_admin_kernel::api::time_ms::unix_millis_now;
use flare_admin_notices::api::NewAnnouncement;

use axum::{
    Json,
    extract::{Extension, Path, Query, State},
};
use flare_admin_kernel::api::Page;
use flare_admin_notices::api::{CommandHandler, QueryHandler};
use serde_json::json;

fn platform_only(a: &Actor) -> Result<(), ApiError> {
    if a.tenant_id.is_some() {
        return Err(ApiError::forbidden());
    }
    Ok(())
}
#[derive(serde::Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    keyword: Option<String>,
}
pub async fn list<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Query(q): Query<ListQuery>,
) -> ApiResult {
    platform_only(&a)?;
    ok(QueryHandler(s.notices())
        .list(Page {
            page: q.page,
            page_size: q.page_size,
            keyword: q.keyword,
        })
        .await?)
}
pub async fn get<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    platform_only(&a)?;
    ok(serde_json::to_value(QueryHandler(s.notices()).get(&id).await?).unwrap_or_default())
}
pub async fn create<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Json(b): Json<crate::notices::dto::AnnouncementInput>,
) -> ApiResult {
    let b: NewAnnouncement = b.into();
    platform_only(&a)?;
    ok(serde_json::to_value(
        CommandHandler(s.notices())
            .create(b, &a.id, unix_millis_now())
            .await?,
    )
    .unwrap_or_default())
}
pub async fn update<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Json(b): Json<crate::notices::dto::AnnouncementInput>,
) -> ApiResult {
    let b: NewAnnouncement = b.into();
    platform_only(&a)?;
    ok(serde_json::to_value(
        CommandHandler(s.notices())
            .update(&id, b, &a.id, unix_millis_now())
            .await?,
    )
    .unwrap_or_default())
}
pub async fn delete<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    platform_only(&a)?;
    CommandHandler(s.notices()).delete(&id).await?;
    ok(json!({}))
}
/// Any signed-in account: announcements addressed to everyone or to its tenant.
pub async fn mine<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
) -> ApiResult {
    ok(serde_json::to_value(
        QueryHandler(s.notices())
            .visible(a.tenant_id.as_deref(), unix_millis_now())
            .await?,
    )
    .unwrap_or_default())
}
