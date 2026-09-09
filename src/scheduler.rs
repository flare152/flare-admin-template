//! Fixed handler registry; PostgreSQL leases coordinate multiple API instances.
use crate::{AppState, error::ApiError};
use chrono::Utc;
use cron::Schedule;
use serde_json::{Value, json};
use sqlx::Row;
use std::{str::FromStr, time::Duration};
pub const HANDLERS: &[&str] = &["system.heartbeat", "dictionary.statistics"];
pub fn next_run(expression: &str) -> Result<i64, ApiError> {
    let schedule = Schedule::from_str(expression).map_err(|_| {
        ApiError::bad("Cron 使用 6 或 7 段格式：秒 分 时 日 月 星期 [年]，时区 UTC")
    })?;
    schedule
        .upcoming(Utc)
        .next()
        .map(|t| t.timestamp_millis())
        .ok_or_else(|| ApiError::bad("Cron 没有未来执行时间"))
}
pub async fn run(s: AppState, mut stop: tokio::sync::watch::Receiver<bool>) -> anyhow::Result<()> {
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            _=stop.changed()=>{break;}
            _=interval.tick()=>{ if let Err(e)=tick(&s).await{tracing::error!(error=%e,"scheduler tick failed");} }
        }
    }
    Ok(())
}
pub async fn tick(s: &AppState) -> anyhow::Result<bool> {
    let mut tx = s.pool.begin().await?;
    sqlx::query("UPDATE sys_job_runs SET status='timed_out',finished_at=ms_now(),output='{\"error\":\"worker lease expired\"}' WHERE status='running' AND lease_until<ms_now()").execute(&mut *tx).await?;
    let row=sqlx::query("SELECT j.* FROM sys_jobs j JOIN iam_tenants t ON t.id=j.tenant_id WHERE t.is_active AND (j.run_requested OR (j.enabled AND j.next_run_at<=ms_now())) AND j.lease_until<ms_now() ORDER BY j.next_run_at FOR UPDATE OF j SKIP LOCKED LIMIT 1").fetch_optional(&mut *tx).await?;
    let Some(row) = row else {
        tx.commit().await?;
        return Ok(false);
    };
    let id: String = row.get("id");
    let tenant: String = row.get("tenant_id");
    let handler: String = row.get("handler");
    let params: Value = row.get("params");
    let cron: String = row.get("cron");
    let manual: bool = row.get("run_requested");
    let run_id = uuid::Uuid::new_v4().to_string();
    let next = next_run(&cron).map_err(|e| anyhow::anyhow!(e.1))?;
    sqlx::query("UPDATE sys_jobs SET lease_token=$2,lease_until=ms_now()+90000,run_requested=FALSE,next_run_at=$3 WHERE id=$1").bind(&id).bind(&run_id).bind(next).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO sys_job_runs(id,tenant_id,job_id,handler,params,status,trigger_source,lease_until) VALUES($1,$2,$3,$4,$5,'running',$6,ms_now()+90000)").bind(&run_id).bind(&tenant).bind(&id).bind(&handler).bind(&params).bind(if manual{"manual"}else{"schedule"}).execute(&mut *tx).await?;
    tx.commit().await?;
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        execute(s, &tenant, &handler, &params, &run_id),
    )
    .await;
    let (status, output) = match result {
        Ok(Ok(v)) => ("success", v),
        Ok(Err(e)) => {
            tracing::warn!(error=%e,%run_id,"job failed");
            (
                "failed",
                json!({"error":"任务执行失败，请根据运行 ID 查询服务日志"}),
            )
        }
        Err(_) => ("timed_out", json!({"error":"任务超过 30 秒执行上限"})),
    };
    let mut tx = s.pool.begin().await?;
    let n=sqlx::query("UPDATE sys_jobs SET lease_until=0,lease_token=NULL WHERE id=$1 AND lease_token=$2 AND lease_until>ms_now()").bind(&id).bind(&run_id).execute(&mut *tx).await?.rows_affected();
    if n == 1 {
        sqlx::query("UPDATE sys_job_runs SET status=$2,output=$3,finished_at=ms_now() WHERE id=$1 AND status='running'").bind(&run_id).bind(status).bind(output).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(true)
}
async fn execute(
    s: &AppState,
    tenant: &str,
    handler: &str,
    _params: &Value,
    run_id: &str,
) -> anyhow::Result<Value> {
    match handler {
        "system.heartbeat" => {
            sqlx::query("SELECT 1").execute(&s.pool).await?;
            Ok(json!({"message":"数据库连接正常","run_id":run_id}))
        }
        "dictionary.statistics" => {
            let count: i64 =
                sqlx::query_scalar("SELECT count(*) FROM sys_dictionaries WHERE tenant_id=$1")
                    .bind(tenant)
                    .fetch_one(&s.pool)
                    .await?;
            Ok(json!({"dictionary_count":count}))
        }
        _ => anyhow::bail!("unknown handler"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_cron() {
        assert!(next_run("0 */5 * * * *").unwrap() > Utc::now().timestamp_millis());
        assert!(next_run("not-a-cron").is_err());
    }
}
