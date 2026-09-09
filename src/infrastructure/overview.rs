//! Dashboard CQRS read projection across module tables; no domain mutation.
use crate::error::ApiError;
use serde_json::Value;
pub async fn query(pool: &sqlx::PgPool, tenant: Option<&str>) -> Result<Value, ApiError> {
    let v:Value=sqlx::query_scalar("SELECT jsonb_build_object('employees',(SELECT count(*) FROM flare_iam_employees WHERE tenant_id IS NOT DISTINCT FROM $1),'dictionaries',(SELECT count(*) FROM flare_dictionaries WHERE tenant_id=$1),'jobs',(SELECT count(*) FROM flare_jobs WHERE tenant_id=$1),'operations',(SELECT count(*) FROM flare_operation_logs WHERE tenant_id IS NOT DISTINCT FROM $1),'failed_runs',(SELECT count(*) FROM flare_job_runs WHERE tenant_id=$1 AND status IN ('failed','timed_out') AND started_at>ms_now()-86400000))").bind(tenant).fetch_one(pool).await?;
    Ok(v)
}
