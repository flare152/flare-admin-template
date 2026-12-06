//! HTTP adapter of the asset context (layout §3 C3): its route rows and thin handlers that take
//! the Actor, call one handler of this context and map the answer. Only this layer may use
//! axum and `flare-admin-http`; the host mounts [`routes`] in its table through `api::routes`.
use crate::api::{CommandHandler, Input, Postgres, QueryHandler, Record, RecordPage};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
};
use flare_admin_http::{Actor, AdminHost, ApiResult, Route, ok, routes};
use flare_admin_kernel::Page;
fn repo<S: AdminHost>(s: &S) -> Postgres {
    Postgres {
        pool: s.pool().clone(),
    }
}
pub async fn list<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Query(page): Query<Page>,
) -> ApiResult<RecordPage> {
    ok(QueryHandler(repo(&s))
        .list(&flare_admin_http::guard::scope::own_tenant(&a)?, page)
        .await?)
}
pub async fn detail<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult<Record> {
    ok(QueryHandler(repo(&s))
        .detail(&flare_admin_http::guard::scope::own_tenant(&a)?, &id)
        .await?)
}
pub async fn create<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Json(input): Json<Input>,
) -> ApiResult<Record> {
    let tenant = flare_admin_http::guard::scope::own_tenant(&a)?;
    let id = CommandHandler(repo(&s)).create(&tenant, input).await?;
    ok(QueryHandler(repo(&s)).detail(&tenant, &id).await?)
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    revision: i64,
    input: Input,
}
pub async fn update<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Json(b): Json<Update>,
) -> ApiResult<Record> {
    let tenant = flare_admin_http::guard::scope::own_tenant(&a)?;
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
pub async fn delete<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Query(b): Query<Revision>,
) -> ApiResult {
    CommandHandler(repo(&s))
        .delete(
            &flare_admin_http::guard::scope::own_tenant(&a)?,
            &id,
            b.revision,
        )
        .await?;
    ok(serde_json::json!("ok"))
}

/// This context's rows of the host's route table.
pub fn routes<S: AdminHost>() -> Vec<Route<S>> {
    routes! {
        GET "/api/v1/admin/system/assets" => crate::interface::list::<S>, Query, Permission("admin:assets"), [];
        POST "/api/v1/admin/system/assets" => crate::interface::create::<S>, Command, Permission("admin:assets:create"), [];
        GET "/api/v1/admin/system/assets/{id}" => crate::interface::detail::<S>, Query, Permission("admin:assets"), [];
        PUT "/api/v1/admin/system/assets/{id}" => crate::interface::update::<S>, Command, Permission("admin:assets:update"), [];
        DELETE "/api/v1/admin/system/assets/{id}" => crate::interface::delete::<S>, Command, Permission("admin:assets:delete"), [];
    }
}
