use crate::{
    AppState,
    error::{ApiResult, ok},
    interface::http::guard::access::Actor,
};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
};
use flare_admin_asset::api::{CommandHandler, Input, Postgres, QueryHandler, Record, RecordPage};
use flare_admin_kernel::Page;
fn repo(s: &AppState) -> Postgres {
    Postgres {
        pool: s.pool.clone(),
    }
}
pub async fn list(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Query(page): Query<Page>,
) -> ApiResult<RecordPage> {
    ok(QueryHandler(repo(&s))
        .list(&crate::interface::http::guard::scope::own_tenant(&a)?, page)
        .await?)
}
pub async fn detail(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult<Record> {
    ok(QueryHandler(repo(&s))
        .detail(&crate::interface::http::guard::scope::own_tenant(&a)?, &id)
        .await?)
}
pub async fn create(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Json(input): Json<Input>,
) -> ApiResult<Record> {
    let tenant = crate::interface::http::guard::scope::own_tenant(&a)?;
    let id = CommandHandler(repo(&s)).create(&tenant, input).await?;
    ok(QueryHandler(repo(&s)).detail(&tenant, &id).await?)
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    revision: i64,
    input: Input,
}
pub async fn update(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Json(b): Json<Update>,
) -> ApiResult<Record> {
    let tenant = crate::interface::http::guard::scope::own_tenant(&a)?;
    CommandHandler(repo(&s))
        .update(&tenant, &id, b.revision, b.input)
        .await?;
    ok(QueryHandler(repo(&s)).detail(&tenant, &id).await?)
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    revision: i64,
}
pub async fn delete(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Query(b): Query<Revision>,
) -> ApiResult {
    CommandHandler(repo(&s))
        .delete(
            &crate::interface::http::guard::scope::own_tenant(&a)?,
            &id,
            b.revision,
        )
        .await?;
    ok(serde_json::json!("ok"))
}
