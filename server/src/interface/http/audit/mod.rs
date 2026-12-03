pub mod dto;
use crate::{
    AppState,
    error::{ApiError, ApiResult, ok},
    interface::http::guard::access::Actor,
};
use axum::extract::{Extension, Query, State};
use flare_admin_audit::api::QueryHandler;
pub async fn list(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Query(p): Query<crate::interface::http::audit::dto::LogQuery>,
) -> ApiResult {
    ok(
        QueryHandler(crate::bootstrap::wire::audit::postgres(s.pool))
            .list(a.tenant_id.as_deref(), p.into())
            .await?,
    )
}
pub async fn requests(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Query(filter): Query<flare_admin_audit::api::Filter>,
) -> ApiResult {
    ok(
        flare_admin_audit::api::Store::new(s.pool, s.iam.resources.clone())
            .requests(a.tenant_id.as_deref(), filter)
            .await?,
    )
}
pub async fn health(State(s): State<AppState>, Extension(a): Extension<Actor>) -> ApiResult {
    if a.tenant_id.is_some() {
        return Err(ApiError::forbidden());
    }
    ok(
        flare_admin_audit::api::Store::new(s.pool, s.iam.resources.clone())
            .health()
            .await?,
    )
}
