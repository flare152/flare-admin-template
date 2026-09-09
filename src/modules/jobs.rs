use super::dictionary::Page;
use crate::{
    AppState,
    error::{ApiError, ApiResult, ok, required},
    guard::Actor,
    scheduler,
};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};
#[derive(Deserialize)]
pub struct Input {
    pub name: String,
    pub handler: String,
    pub cron: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "empty")]
    pub params: Value,
}
fn empty() -> Value {
    json!({})
}
fn validate(b: &Input) -> Result<i64, ApiError> {
    required(&b.name, "任务名称", 128)?;
    if !scheduler::HANDLERS.contains(&b.handler.as_str()) {
        return Err(ApiError::bad("请选择已注册的任务处理器"));
    }
    if !b.params.is_object() || b.params.to_string().len() > 8192 {
        return Err(ApiError::bad("任务参数必须是 8KB 以内的 JSON 对象"));
    }
    scheduler::next_run(&b.cron)
}
pub async fn handlers() -> ApiResult {
    ok(
        json!([{"value":"system.heartbeat","label":"系统心跳检查"},{"value":"dictionary.statistics","label":"字典统计"}]),
    )
}
pub async fn list(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Query(p): Query<Page>,
) -> ApiResult {
    let t = a.tenant()?;
    let (page, size) = p.bounds();
    let q = format!("%{}%", p.keyword.unwrap_or_default());
    let total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sys_jobs WHERE tenant_id=$1 AND name ILIKE $2")
            .bind(t)
            .bind(&q)
            .fetch_one(&s.pool)
            .await?;
    let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(j) FROM sys_jobs j WHERE tenant_id=$1 AND name ILIKE $2 ORDER BY created_at DESC,id DESC LIMIT $3 OFFSET $4").bind(t).bind(q).bind(size).bind((page-1)*size).fetch_all(&s.pool).await?;
    ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
}
pub async fn create(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Json(b): Json<Input>,
) -> ApiResult {
    let next = validate(&b)?;
    let row:Value=sqlx::query_scalar("INSERT INTO sys_jobs AS j(tenant_id,name,handler,cron,enabled,params,next_run_at) VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING to_jsonb(j)").bind(a.tenant()?).bind(b.name).bind(b.handler).bind(b.cron).bind(b.enabled).bind(b.params).bind(next).fetch_one(&s.pool).await?;
    ok(row)
}
pub async fn update(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Json(b): Json<Input>,
) -> ApiResult {
    let next = validate(&b)?;
    let row:Value=sqlx::query_scalar("UPDATE sys_jobs AS j SET name=$3,handler=$4,cron=$5,enabled=$6,params=$7,next_run_at=$8,updated_at=ms_now() WHERE tenant_id=$1 AND id=$2 AND lease_until<ms_now() RETURNING to_jsonb(j)").bind(a.tenant()?).bind(id).bind(b.name).bind(b.handler).bind(b.cron).bind(b.enabled).bind(b.params).bind(next).fetch_optional(&s.pool).await?.ok_or_else(||ApiError(StatusCode::CONFLICT,"任务不存在或正在运行，请刷新后重试".into()))?;
    ok(row)
}
pub async fn delete(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    let n =
        sqlx::query("DELETE FROM sys_jobs WHERE tenant_id=$1 AND id=$2 AND lease_until<ms_now()")
            .bind(a.tenant()?)
            .bind(id)
            .execute(&s.pool)
            .await?
            .rows_affected();
    if n == 0 {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "任务不存在或正在运行".into(),
        ));
    }
    ok(json!("ok"))
}
pub async fn trigger(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    let n=sqlx::query("UPDATE sys_jobs SET run_requested=TRUE,updated_at=ms_now() WHERE tenant_id=$1 AND id=$2 AND NOT run_requested AND lease_until<ms_now()").bind(a.tenant()?).bind(id).execute(&s.pool).await?.rows_affected();
    if n == 0 {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "任务不存在、已排队或正在运行".into(),
        ));
    }
    ok(json!("已加入执行队列"))
}
pub async fn runs(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Query(p): Query<Page>,
) -> ApiResult {
    let (page, size) = p.bounds();
    let t = a.tenant()?;
    let total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sys_job_runs WHERE tenant_id=$1 AND job_id=$2")
            .bind(t)
            .bind(&id)
            .fetch_one(&s.pool)
            .await?;
    let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(r) FROM sys_job_runs r WHERE tenant_id=$1 AND job_id=$2 ORDER BY started_at DESC LIMIT $3 OFFSET $4").bind(t).bind(id).bind(size).bind((page-1)*size).fetch_all(&s.pool).await?;
    ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
}
