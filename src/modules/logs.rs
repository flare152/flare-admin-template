use crate::{
    AppState,
    error::{ApiResult, ok},
    guard::Actor,
};
use axum::extract::{Extension, Query, State};
use serde::Deserialize;
use serde_json::{Value, json};
#[derive(Deserialize)]
pub struct Filter {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub keyword: Option<String>,
    pub status: Option<i32>,
}
pub async fn list(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Query(p): Query<Filter>,
) -> ApiResult {
    let page = p.page.unwrap_or(1).clamp(1, 1_000_000);
    let size = p.page_size.unwrap_or(20).clamp(1, 100);
    let q = format!("%{}%", p.keyword.unwrap_or_default());
    let total:i64=sqlx::query_scalar("SELECT count(*) FROM sys_operation_logs WHERE tenant_id IS NOT DISTINCT FROM $1 AND (actor_name ILIKE $2 OR path ILIKE $2 OR request_id ILIKE $2) AND ($3::integer IS NULL OR status=$3)").bind(&a.tenant_id).bind(&q).bind(p.status).fetch_one(&s.pool).await?;
    let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(l) FROM sys_operation_logs l WHERE tenant_id IS NOT DISTINCT FROM $1 AND (actor_name ILIKE $2 OR path ILIKE $2 OR request_id ILIKE $2) AND ($3::integer IS NULL OR status=$3) ORDER BY created_at DESC,id DESC LIMIT $4 OFFSET $5").bind(&a.tenant_id).bind(q).bind(p.status).bind(size).bind((page-1)*size).fetch_all(&s.pool).await?;
    ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
}
pub async fn overview(State(s): State<AppState>, Extension(a): Extension<Actor>) -> ApiResult {
    let v:Value=sqlx::query_scalar("SELECT jsonb_build_object('employees',(SELECT count(*) FROM iam_employees WHERE tenant_id IS NOT DISTINCT FROM $1),'dictionaries',(SELECT count(*) FROM sys_dictionaries WHERE tenant_id=$1),'jobs',(SELECT count(*) FROM sys_jobs WHERE tenant_id=$1),'operations',(SELECT count(*) FROM sys_operation_logs WHERE tenant_id IS NOT DISTINCT FROM $1),'failed_runs',(SELECT count(*) FROM sys_job_runs WHERE tenant_id=$1 AND status IN ('failed','timed_out') AND started_at>ms_now()-86400000))").bind(&a.tenant_id).fetch_one(&s.pool).await?;
    ok(v)
}
