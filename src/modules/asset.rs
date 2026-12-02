use crate::{
    AppState,
    error::{ApiResult, ok},
    guard::Actor,
};
use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    routing::get,
};
use flare_admin_asset::{
    application::{
        commands::CommandHandler,
        queries::{QueryHandler, Record, RecordPage},
    },
    domain::Input,
    infrastructure::Postgres,
};
use flare_admin_kernel::{Page, TenantId};
fn repo(s: &AppState) -> Postgres {
    Postgres {
        pool: s.pool.clone(),
    }
}
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/admin/system/assets", get(list).post(create))
        .route(
            "/api/v1/admin/system/assets/{id}",
            get(detail).put(update).delete(delete),
        )
}
async fn list(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Query(page): Query<Page>,
) -> ApiResult<RecordPage> {
    ok(QueryHandler(repo(&s))
        .list(&TenantId::new(a.tenant()?)?, page)
        .await?)
}
async fn detail(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult<Record> {
    ok(QueryHandler(repo(&s))
        .detail(&TenantId::new(a.tenant()?)?, &id)
        .await?)
}
async fn create(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Json(input): Json<Input>,
) -> ApiResult<Record> {
    let tenant = TenantId::new(a.tenant()?)?;
    let id = CommandHandler(repo(&s)).create(&tenant, input).await?;
    ok(QueryHandler(repo(&s)).detail(&tenant, &id).await?)
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    revision: i64,
    input: Input,
}
async fn update(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Json(b): Json<Update>,
) -> ApiResult<Record> {
    let tenant = TenantId::new(a.tenant()?)?;
    CommandHandler(repo(&s))
        .update(&tenant, &id, b.revision, b.input)
        .await?;
    ok(QueryHandler(repo(&s)).detail(&tenant, &id).await?)
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Revision {
    revision: i64,
}
async fn delete(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Query(b): Query<Revision>,
) -> ApiResult {
    CommandHandler(repo(&s))
        .delete(&TenantId::new(a.tenant()?)?, &id, b.revision)
        .await?;
    ok(serde_json::json!("ok"))
}
