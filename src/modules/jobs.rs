use crate::{
    AppState,
    error::{ApiResult, ok},
    guard::Actor,
};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
};
use flare_admin_kernel::{Page, TenantId};
use flare_admin_scheduler::{
    application::{
        commands::{CommandHandler, SaveJob},
        queries::QueryHandler,
    },
    domain::Input,
    infrastructure::Postgres,
};
fn repo(s: &AppState) -> Postgres {
    Postgres {
        pool: s.pool.clone(),
    }
}
fn commands(s: &AppState) -> CommandHandler<Postgres> {
    CommandHandler {
        repository: repo(s),
        registry: s.tasks.clone(),
    }
}
pub async fn handlers(State(s): State<AppState>) -> ApiResult {
    ok(s.tasks.descriptors())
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
pub async fn runs(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Query(p): Query<Page>,
) -> ApiResult {
    ok(QueryHandler(repo(&s))
        .runs(&TenantId::new(a.tenant()?)?, &id, p)
        .await?)
}
async fn save(s: AppState, a: Actor, id: Option<String>, b: Input) -> ApiResult {
    let t = TenantId::new(a.tenant()?)?;
    let id = commands(&s)
        .save(SaveJob {
            tenant: t.clone(),
            id,
            input: b,
        })
        .await?;
    ok(QueryHandler(repo(&s)).detail(&t, &id).await?)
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
    commands(&s)
        .delete(&TenantId::new(a.tenant()?)?, &id)
        .await?;
    ok(serde_json::json!("ok"))
}
pub async fn trigger(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    commands(&s)
        .trigger(&TenantId::new(a.tenant()?)?, &id)
        .await?;
    ok(serde_json::json!("已加入执行队列"))
}
