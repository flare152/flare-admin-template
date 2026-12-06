pub mod dto;
use crate::PlatformHost;
use axum::extract::{Extension, Query, State};
use flare_admin_audit::api::QueryHandler;
use flare_admin_http::{Actor, ApiError, ApiResult, ok};
pub async fn list<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Query(p): Query<crate::audit::dto::LogQuery>,
) -> ApiResult {
    ok(QueryHandler(flare_admin_audit::api::Postgres {
        pool: s.pool().clone(),
    })
    .list(a.tenant_id.as_deref(), p.into())
    .await?)
}
pub async fn requests<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Query(filter): Query<flare_admin_audit::api::Filter>,
) -> ApiResult {
    ok(
        flare_admin_audit::api::Store::new(s.pool().clone(), s.iam_host().resources.clone())
            .requests(a.tenant_id.as_deref(), filter)
            .await?,
    )
}
pub async fn health<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
) -> ApiResult {
    if a.tenant_id.is_some() {
        return Err(ApiError::forbidden());
    }
    ok(
        flare_admin_audit::api::Store::new(s.pool().clone(), s.iam_host().resources.clone())
            .health()
            .await?,
    )
}
