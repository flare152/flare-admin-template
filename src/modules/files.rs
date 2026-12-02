use crate::{
    AppState,
    error::{ApiError, ApiResult, ok},
    guard::Actor,
};
use axum::{
    Json,
    extract::{Extension, Multipart, Path, Query, State},
    http::header,
    response::{IntoResponse, Response},
};
use flare_admin_files::{
    application::{
        commands::{CommandHandler, UploadFile},
        queries::QueryHandler,
    },
    infrastructure::Postgres,
};
use flare_admin_kernel::{Page, TenantId};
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
pub async fn upload(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    mut form: Multipart,
) -> ApiResult {
    let t = TenantId::new(a.tenant()?)?;
    let field = form
        .next_field()
        .await
        .map_err(|_| ApiError::bad("无法读取上传文件"))?
        .ok_or_else(|| ApiError::bad("请选择文件"))?;
    if field.name() != Some("file") {
        return Err(ApiError::bad("使用 file 字段上传单个文件"));
    }
    let name = field
        .file_name()
        .ok_or_else(|| ApiError::bad("缺少文件名"))?
        .to_owned();
    let bytes = field
        .bytes()
        .await
        .map_err(|_| ApiError::bad("文件不能超过 10 MB"))?
        .to_vec();
    if form
        .next_field()
        .await
        .map_err(|_| ApiError::bad("上传格式无效"))?
        .is_some()
    {
        return Err(ApiError::bad("每次只能上传一个文件"));
    }
    let id = CommandHandler(repo(&s))
        .upload(UploadFile {
            tenant: t.clone(),
            actor: a.id,
            name,
            bytes,
        })
        .await?;
    ok(QueryHandler(repo(&s)).detail(&t, &id).await?)
}
#[derive(serde::Deserialize)]
pub struct Rename {
    pub name: String,
}
pub async fn rename(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Json(b): Json<Rename>,
) -> ApiResult {
    let t = TenantId::new(a.tenant()?)?;
    CommandHandler(repo(&s)).rename(&t, &id, b.name).await?;
    ok(QueryHandler(repo(&s)).detail(&t, &id).await?)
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
pub async fn download(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let f = QueryHandler(repo(&s))
        .download(&TenantId::new(a.tenant()?)?, &id)
        .await?;
    let encoded = f
        .name
        .bytes()
        .map(|b| format!("%{b:02X}"))
        .collect::<String>();
    let mut out = f.bytes.into_response();
    out.headers_mut().insert(
        header::CONTENT_TYPE,
        "application/octet-stream".parse().unwrap(),
    );
    out.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        format!("attachment; filename=\"download\"; filename*=UTF-8''{encoded}")
            .parse()
            .map_err(|_| ApiError::bad("文件名无效"))?,
    );
    out.headers_mut()
        .insert(header::CACHE_CONTROL, "private, no-store".parse().unwrap());
    out.headers_mut()
        .insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    Ok(out)
}
