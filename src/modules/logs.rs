use crate::{
    AppState,
    error::{ApiResult, ok},
    guard::Actor,
};
use axum::extract::{Extension, Query, State};
use flare_admin_audit::{
    application::queries::{Filter, QueryHandler},
    infrastructure::Postgres,
};
pub async fn list(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Query(p): Query<Filter>,
) -> ApiResult {
    ok(QueryHandler(Postgres { pool: s.pool })
        .list(a.tenant_id.as_deref(), p)
        .await?)
}
pub async fn overview(State(s): State<AppState>, Extension(a): Extension<Actor>) -> ApiResult {
    ok(crate::infrastructure::overview::query(&s.pool, a.tenant_id.as_deref()).await?)
}
