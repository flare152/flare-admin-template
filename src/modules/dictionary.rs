use crate::{
    AppState,
    error::{ApiResult, ok},
    guard::Actor,
};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
};
use flare_dictionary::{
    application::{
        commands::{CommandHandler, SaveDictionary},
        queries::QueryHandler,
    },
    domain::Input,
    infrastructure::Postgres,
};
use flare_kernel::{Page, TenantId};
fn repo(s: &AppState) -> Postgres {
    Postgres {
        pool: s.pool.clone(),
    }
}
pub async fn list(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Query(p): Query<Page>,
) -> ApiResult {
    ok(QueryHandler(repo(&s))
        .list(&TenantId::new(a.tenant()?)?, p)
        .await?)
}
pub async fn detail(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    ok(QueryHandler(repo(&s))
        .detail(&TenantId::new(a.tenant()?)?, &id, false)
        .await?)
}
pub async fn by_code(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(code): Path<String>,
) -> ApiResult {
    ok(QueryHandler(repo(&s))
        .detail(&TenantId::new(a.tenant()?)?, &code, true)
        .await?)
}
async fn save(s: AppState, a: Actor, id: Option<String>, b: Input) -> ApiResult {
    let t = TenantId::new(a.tenant()?)?;
    let id = CommandHandler(repo(&s))
        .save(SaveDictionary {
            tenant: t.clone(),
            id,
            input: b,
        })
        .await?;
    ok(QueryHandler(repo(&s)).detail(&t, &id, false).await?)
}
pub async fn create(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Json(b): Json<Input>,
) -> ApiResult {
    save(s, a, None, b).await
}
pub async fn update(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Json(b): Json<Input>,
) -> ApiResult {
    save(s, a, Some(id), b).await
}
pub async fn delete(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    CommandHandler(repo(&s))
        .delete(&TenantId::new(a.tenant()?)?, &id)
        .await?;
    ok(serde_json::json!("ok"))
}
