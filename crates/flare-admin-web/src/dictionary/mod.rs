use crate::PlatformHost;
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
    http::HeaderMap,
};
use flare_admin_dictionary::api::{
    CategoryInput, CommandHandler, DictionaryFilter, Input, Postgres, QueryHandler, SaveDictionary,
};
use flare_admin_http::{Actor, ApiResult, ok};
fn repo<S: PlatformHost>(s: &S) -> Postgres {
    Postgres {
        pool: s.pool().clone(),
    }
}
pub async fn list<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Query(p): Query<DictionaryFilter>,
) -> ApiResult {
    ok(QueryHandler(repo(&s))
        .list(&flare_admin_http::guard::scope::own_tenant(&a)?, p)
        .await?)
}
pub async fn detail<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    ok(QueryHandler(repo(&s))
        .detail(&flare_admin_http::guard::scope::own_tenant(&a)?, &id, false)
        .await?)
}
pub async fn by_code<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(code): Path<String>,
) -> ApiResult {
    ok(QueryHandler(repo(&s))
        .detail(
            &flare_admin_http::guard::scope::own_tenant(&a)?,
            &code,
            true,
        )
        .await?)
}
async fn save<S: PlatformHost>(s: S, a: Actor, id: Option<String>, b: Input) -> ApiResult {
    let t = flare_admin_http::guard::scope::own_tenant(&a)?;
    let id = CommandHandler(repo(&s))
        .save(SaveDictionary {
            tenant: t.clone(),
            id,
            input: b,
        })
        .await?;
    ok(QueryHandler(repo(&s)).detail(&t, &id, false).await?)
}
pub async fn create<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Json(b): Json<Input>,
) -> ApiResult {
    save(s, a, None, b).await
}
pub async fn update<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Json(b): Json<Input>,
) -> ApiResult {
    save(s, a, Some(id), b).await
}
pub async fn delete<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    CommandHandler(repo(&s))
        .delete(&flare_admin_http::guard::scope::own_tenant(&a)?, &id)
        .await?;
    ok(serde_json::json!("ok"))
}

pub async fn categories<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
) -> ApiResult {
    ok(QueryHandler(repo(&s))
        .categories(&flare_admin_http::guard::scope::own_tenant(&a)?)
        .await?)
}
pub async fn create_category<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Json(b): Json<CategoryInput>,
) -> ApiResult {
    ok(serde_json::json!(
        CommandHandler(repo(&s))
            .save_category(&flare_admin_http::guard::scope::own_tenant(&a)?, None, b)
            .await?
    ))
}
pub async fn update_category<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Json(b): Json<CategoryInput>,
) -> ApiResult {
    ok(serde_json::json!(
        CommandHandler(repo(&s))
            .save_category(
                &flare_admin_http::guard::scope::own_tenant(&a)?,
                Some(id),
                b
            )
            .await?
    ))
}
pub async fn delete_category<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    CommandHandler(repo(&s))
        .delete_category(&flare_admin_http::guard::scope::own_tenant(&a)?, &id)
        .await?;
    ok(serde_json::json!("ok"))
}
pub async fn options<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> ApiResult {
    let locale = s.localizer().request_locale(&headers);
    let mut options = QueryHandler(repo(&s))
        .options(&flare_admin_http::guard::scope::own_tenant(&a)?, &code)
        .await?;
    for option in &mut options {
        option.label =
            flare_admin_kernel::localization::translated(&option.label_i18n, locale, &option.label)
                .to_owned();
    }
    ok(serde_json::json!(options))
}
