use crate::PlatformHost;
use axum::{
    Json,
    extract::{Extension, Multipart, Path, Query, State},
    http::header,
    response::{IntoResponse, Response},
};
use flare_admin_files::api::{CommandHandler, Postgres, QueryHandler, UploadFile};
use flare_admin_http::{Actor, ApiError, ApiResult, ok};
use flare_admin_kernel::Page;
fn repo<S: PlatformHost>(s: &S) -> Postgres {
    Postgres::new(s.pool().clone(), s.file_bytes().clone())
}
pub async fn list<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Query(p): Query<Page>,
) -> ApiResult {
    ok(QueryHandler(repo(&s))
        .list(&flare_admin_http::guard::scope::own_tenant(&a)?, p)
        .await?)
}
pub async fn upload<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    mut form: Multipart,
) -> ApiResult {
    let t = flare_admin_http::guard::scope::own_tenant(&a)?;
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
pub async fn rename<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Json(b): Json<Rename>,
) -> ApiResult {
    let t = flare_admin_http::guard::scope::own_tenant(&a)?;
    CommandHandler(repo(&s)).rename(&t, &id, b.name).await?;
    ok(QueryHandler(repo(&s)).detail(&t, &id).await?)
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
pub async fn download<S: PlatformHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let f = QueryHandler(repo(&s))
        .download(&flare_admin_http::guard::scope::own_tenant(&a)?, &id)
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
