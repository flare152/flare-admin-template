use crate::{
    application::*,
    domain::{Claim, Job, Outcome, next_run},
};
use async_trait::async_trait;
use flare_admin_kernel::Error;
use flare_admin_kernel::{Page, Result, TenantId};
use serde_json::Value;
use serde_json::json;
use sqlx::Row;
#[derive(Clone)]
pub struct Postgres {
    pub pool: sqlx::PgPool,
}
#[async_trait]
impl JobRepository for Postgres {
    async fn save(&self, t: &TenantId, id: Option<String>, job: Job) -> Result<String> {
        let b = job.input;
        let next = job.next_run_at;
        if let Some(id) = id {
            let row:Option<String>=sqlx::query_scalar("UPDATE flare_jobs AS j SET name=$3,handler=$4,cron=$5,enabled=$6,params=$7,next_run_at=$8,updated_at=ms_now() WHERE tenant_id=$1 AND id=$2 AND lease_until<ms_now() RETURNING id")
            .bind(t.as_str())
            .bind(&id)
            .bind(b.name)
            .bind(b.handler)
            .bind(b.cron)
            .bind(b.enabled)
            .bind(b.params)
            .bind(next)
            .fetch_optional(&self.pool)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
            match row {
                Some(id) => Ok(id),
                None => Err(self.unavailable(t, &id).await?),
            }
        } else {
            let row:String=sqlx::query_scalar("INSERT INTO flare_jobs AS j(tenant_id,name,handler,cron,enabled,params,next_run_at) VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING id")
            .bind(t.as_str())
            .bind(b.name)
            .bind(b.handler)
            .bind(b.cron)
            .bind(b.enabled)
            .bind(b.params)
            .bind(next)
            .fetch_one(&self.pool)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
            Ok(row)
        }
    }
    async fn delete(&self, t: &TenantId, id: &str) -> Result<()> {
        let n = sqlx::query(
            "DELETE FROM flare_jobs WHERE tenant_id=$1 AND id=$2 AND lease_until<ms_now()",
        )
        .bind(t.as_str())
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(flare_admin_kernel::infrastructure::map_error)?
        .rows_affected();
        if n == 0 {
            return Err(self.unavailable(t, id).await?);
        }
        Ok(())
    }
    async fn trigger(&self, t: &TenantId, id: &str) -> Result<()> {
        let n=sqlx::query("UPDATE flare_jobs SET run_requested=TRUE,updated_at=ms_now() WHERE tenant_id=$1 AND id=$2 AND NOT run_requested AND lease_until<ms_now()")
            .bind(t.as_str())
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?.rows_affected();
        if n == 0 {
            return Err(self.unavailable(t, id).await?);
        }
        Ok(())
    }
}
#[async_trait]
impl JobReadModel for Postgres {
    async fn list(&self, t: &TenantId, p: Page) -> Result<Value> {
        let t = t.as_str();
        let (page, size) = p.bounds();
        let q = format!("%{}%", p.keyword.unwrap_or_default());
        let total: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM flare_jobs WHERE tenant_id=$1 AND name ILIKE $2",
        )
        .bind(t)
        .bind(&q)
        .fetch_one(&self.pool)
        .await
        .map_err(flare_admin_kernel::infrastructure::map_error)?;
        let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(j) FROM flare_jobs j WHERE tenant_id=$1 AND name ILIKE $2 ORDER BY created_at DESC,id DESC LIMIT $3 OFFSET $4")
            .bind(t)
            .bind(q)
            .bind(size)
            .bind((page-1)*size)
            .fetch_all(&self.pool)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        Ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
    }
    async fn runs(&self, t: &TenantId, id: &str, p: Page) -> Result<Value> {
        let (page, size) = p.bounds();
        let t = t.as_str();
        let total: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM flare_job_runs WHERE tenant_id=$1 AND job_id=$2",
        )
        .bind(t)
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .map_err(flare_admin_kernel::infrastructure::map_error)?;
        let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(r) FROM flare_job_runs r WHERE tenant_id=$1 AND job_id=$2 ORDER BY started_at DESC LIMIT $3 OFFSET $4")
            .bind(t)
            .bind(id)
            .bind(size)
            .bind((page-1)*size)
            .fetch_all(&self.pool)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        Ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
    }
    async fn detail(&self, t: &TenantId, id: &str) -> Result<Value> {
        sqlx::query_scalar("SELECT to_jsonb(j) FROM flare_jobs j WHERE tenant_id=$1 AND id=$2")
            .bind(t.as_str())
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?
            .ok_or(Error::NotFound)
    }
}
#[async_trait]
impl ExecutionRepository for Postgres {
    async fn claim(&self) -> Result<Option<Claim>> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        sqlx::query("UPDATE flare_job_runs SET status='timed_out',finished_at=ms_now(),output='{\"error\":\"worker lease expired\"}' WHERE status='running' AND lease_until<ms_now()")
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        let row=sqlx::query("SELECT j.* FROM flare_jobs j JOIN flare_iam_tenants t ON t.id=j.tenant_id WHERE t.is_active AND (j.run_requested OR (j.enabled AND j.next_run_at<=ms_now())) AND j.lease_until<ms_now() ORDER BY j.next_run_at FOR UPDATE OF j SKIP LOCKED LIMIT 1")
            .fetch_optional(&mut *tx)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        let Some(row) = row else {
            tx.commit()
                .await
                .map_err(flare_admin_kernel::infrastructure::map_error)?;
            return Ok(None);
        };
        let id: String = row.get("id");
        let tenant: String = row.get("tenant_id");
        let handler: String = row.get("handler");
        let params: Value = row.get("params");
        let cron: String = row.get("cron");
        let manual: bool = row.get("run_requested");
        let run_id = uuid::Uuid::new_v4().to_string();
        let next = next_run(&cron)?;
        sqlx::query("UPDATE flare_jobs SET lease_token=$2,lease_until=ms_now()+90000,run_requested=FALSE,next_run_at=$3 WHERE id=$1")
            .bind(&id)
            .bind(&run_id)
            .bind(next)
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        sqlx::query("INSERT INTO flare_job_runs(id,tenant_id,job_id,handler,params,status,trigger_source,lease_until) VALUES($1,$2,$3,$4,$5,'running',$6,ms_now()+90000)")
            .bind(&run_id)
            .bind(&tenant)
            .bind(&id)
            .bind(&handler)
            .bind(&params)
            .bind(if manual{"manual"}else{"schedule"})
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        tx.commit()
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        Ok(Some(Claim {
            job_id: id,
            tenant: TenantId::new(&tenant)?,
            handler,
            params,
            run_id,
        }))
    }
    async fn finish(&self, claim: &Claim, outcome: Outcome) -> Result<()> {
        let (status, output) = outcome.persisted();
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        let n=sqlx::query("UPDATE flare_jobs SET lease_until=0,lease_token=NULL WHERE id=$1 AND lease_token=$2 AND lease_until>ms_now()")
            .bind(&claim.job_id)
            .bind(&claim.run_id)
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?.rows_affected();
        if n == 1 {
            sqlx::query("UPDATE flare_job_runs SET status=$2,output=$3,finished_at=ms_now() WHERE id=$1 AND status='running'")
            .bind(&claim.run_id)
            .bind(status)
            .bind(output)
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        }
        tx.commit()
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        Ok(())
    }
}

impl Postgres {
    async fn unavailable(&self, t: &TenantId, id: &str) -> Result<Error> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM flare_jobs WHERE tenant_id=$1 AND id=$2)",
        )
        .bind(t.as_str())
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .map_err(flare_admin_kernel::infrastructure::map_error)?;
        Ok(if exists {
            Error::Conflict("任务已排队或正在运行，请稍后重试".into())
        } else {
            Error::NotFound
        })
    }
}
