use crate::{
    AppState,
    error::{ApiResult, ok},
    interface::http::guard::access::Actor,
};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
    http::HeaderMap,
};
use flare_admin_dictionary::api::{
    CategoryInput, CommandHandler, DictionaryFilter, Input, Postgres, QueryHandler, SaveDictionary,
};
fn repo(s: &AppState) -> Postgres {
    Postgres {
        pool: s.pool.clone(),
    }
}
pub async fn list(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Query(p): Query<DictionaryFilter>,
) -> ApiResult {
    ok(QueryHandler(repo(&s))
        .list(&crate::interface::http::guard::scope::own_tenant(&a)?, p)
        .await?)
}
pub async fn detail(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    ok(QueryHandler(repo(&s))
        .detail(
            &crate::interface::http::guard::scope::own_tenant(&a)?,
            &id,
            false,
        )
        .await?)
}
pub async fn by_code(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(code): Path<String>,
) -> ApiResult {
    ok(QueryHandler(repo(&s))
        .detail(
            &crate::interface::http::guard::scope::own_tenant(&a)?,
            &code,
            true,
        )
        .await?)
}
async fn save(s: AppState, a: Actor, id: Option<String>, b: Input) -> ApiResult {
    let t = crate::interface::http::guard::scope::own_tenant(&a)?;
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
        .delete(&crate::interface::http::guard::scope::own_tenant(&a)?, &id)
        .await?;
    ok(serde_json::json!("ok"))
}

pub async fn categories(State(s): State<AppState>, Extension(a): Extension<Actor>) -> ApiResult {
    ok(QueryHandler(repo(&s))
        .categories(&crate::interface::http::guard::scope::own_tenant(&a)?)
        .await?)
}
pub async fn create_category(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Json(b): Json<CategoryInput>,
) -> ApiResult {
    ok(serde_json::json!(
        CommandHandler(repo(&s))
            .save_category(
                &crate::interface::http::guard::scope::own_tenant(&a)?,
                None,
                b
            )
            .await?
    ))
}
pub async fn update_category(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Json(b): Json<CategoryInput>,
) -> ApiResult {
    ok(serde_json::json!(
        CommandHandler(repo(&s))
            .save_category(
                &crate::interface::http::guard::scope::own_tenant(&a)?,
                Some(id),
                b
            )
            .await?
    ))
}
pub async fn delete_category(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    CommandHandler(repo(&s))
        .delete_category(&crate::interface::http::guard::scope::own_tenant(&a)?, &id)
        .await?;
    ok(serde_json::json!("ok"))
}
pub async fn options(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let locale = crate::interface::http::guard::localization::request_locale(&headers);
    let mut options = QueryHandler(repo(&s))
        .options(
            &crate::interface::http::guard::scope::own_tenant(&a)?,
            &code,
        )
        .await?;
    for option in &mut options {
        option.label =
            flare_admin_kernel::localization::translated(&option.label_i18n, locale, &option.label)
                .to_owned();
    }
    ok(serde_json::json!(options))
}
