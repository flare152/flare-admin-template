pub mod overview;
mod registered;
pub mod run_evidence;
pub mod tenant_parent;

use crate::persistence::unit_of_work;
use crate::scheduler::{
    application::*,
    domain::{Claim, Job, JobOwner, Outcome, next_run},
};
use async_trait::async_trait;
use flare_admin_kernel::Error;
use flare_admin_kernel::{Page, Result};
pub use registered::verify_registered;
use serde_json::Value;
use serde_json::json;
use sqlx::{Postgres as Pg, Row, Transaction};
use std::sync::Arc;
use tenant_parent::TenantParentFence;
// Owned scheduler transactions bound server work so dropping a waiting future
// cannot leave queued ROLLBACK behind an unbounded lock wait. Never raise a
// stricter session limit; these caps are LOCAL, not pool or borrowed-TX state.
const LOCK_WAIT_MS: i64 = 2_000;
const STATEMENT_MS: i64 = 5_000;
/// Ask for a run of the platform job of `handler` now, in the caller's transaction, so it commits
/// with what the run has to see. A run in progress or already requested covers it.
pub async fn request_run(tx: &mut Transaction<'_, Pg>, handler: &str) -> Result<()> {
    sqlx::query("UPDATE platform_kernel.flare_jobs SET run_requested=TRUE,updated_at=ms_now() WHERE tenant_id='*' AND handler=$1 AND NOT run_requested AND lease_until<ms_now()")
        .bind(handler)
        .execute(&mut **tx)
        .await
        .map_err(flare_admin_kernel::persistence::map_error)?;
    Ok(())
}

/// Records the staff command's effect in the same owner transaction as the write.
#[async_trait]
pub trait JobCommandEvidence: Send + Sync {
    async fn record(
        &self,
        tx: &mut crate::InTx<'_>,
        owner: &JobOwner,
        job_id: &str,
        action: &'static str,
    ) -> Result<()>;
}

#[derive(Clone)]
pub struct Postgres {
    pub pool: sqlx::PgPool,
    tenant_parent: Option<Arc<dyn TenantParentFence>>,
    run_evidence: Option<Arc<dyn run_evidence::RunEvidence>>,
    command_evidence: Option<Arc<dyn JobCommandEvidence>>,
}
#[async_trait]
impl JobRepository for Postgres {
    async fn save(&self, t: &JobOwner, id: Option<String>, job: Job) -> Result<String> {
        self.require_tenant_fence(t)?;
        let mut tx = self.write_tx().await?;
        unit_of_work::reserve(&mut tx).await?;
        if !self.lock_existing_parent(&mut tx, t).await? {
            return Err(Error::NotFound);
        }
        let action = if id.is_some() { "updated" } else { "created" };
        let b = job.input;
        let next = job.next_run_at;
        let saved = if let Some(id) = id {
            let row:Option<String>=sqlx::query_scalar("UPDATE platform_kernel.flare_jobs AS j SET name=$3,handler=$4,cron=$5,enabled=$6,params=$7,next_run_at=$8,updated_at=ms_now() WHERE tenant_id=$1 AND id=$2 AND lease_until<ms_now() RETURNING id")
            .bind(t.as_str())
            .bind(&id)
            .bind(b.name)
            .bind(b.handler)
            .bind(b.cron)
            .bind(b.enabled)
            .bind(b.params)
            .bind(next)
            .fetch_optional(&mut *tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
            match row {
                Some(id) => Ok(id),
                None => Err(self.unavailable_in_tx(&mut tx, t, &id).await?),
            }
        } else {
            sqlx::query_scalar("INSERT INTO platform_kernel.flare_jobs AS j(tenant_id,name,handler,cron,enabled,params,next_run_at) VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING id")
            .bind(t.as_str())
            .bind(b.name)
            .bind(b.handler)
            .bind(b.cron)
            .bind(b.enabled)
            .bind(b.params)
            .bind(next)
            .fetch_one(&mut *tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)
        }?;
        self.record_command(&mut tx, t, &saved, action).await?;
        unit_of_work::stage_response(&mut tx, &saved).await?;
        tx.commit()
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(saved)
    }

    async fn delete(&self, t: &JobOwner, id: &str) -> Result<()> {
        self.require_tenant_fence(t)?;
        let mut tx = self.write_tx().await?;
        unit_of_work::reserve(&mut tx).await?;
        if !self.lock_existing_parent(&mut tx, t).await? {
            return Err(Error::NotFound);
        }
        let n = sqlx::query(
            "DELETE FROM platform_kernel.flare_jobs WHERE tenant_id=$1 AND id=$2 AND lease_until<ms_now()",
        )
        .bind(t.as_str())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(flare_admin_kernel::persistence::map_error)?
        .rows_affected();
        if n == 0 {
            return Err(self.unavailable_in_tx(&mut tx, t, id).await?);
        }
        self.record_command(&mut tx, t, id, "deleted").await?;
        unit_of_work::stage_response(&mut tx, &()).await?;
        tx.commit()
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(())
    }

    async fn trigger(&self, t: &JobOwner, id: &str) -> Result<()> {
        self.require_tenant_fence(t)?;
        let mut tx = self.write_tx().await?;
        unit_of_work::reserve(&mut tx).await?;
        if !self.lock_existing_parent(&mut tx, t).await? {
            return Err(Error::NotFound);
        }
        let n=sqlx::query("UPDATE platform_kernel.flare_jobs SET run_requested=TRUE,updated_at=ms_now() WHERE tenant_id=$1 AND id=$2 AND NOT run_requested AND lease_until<ms_now()")
            .bind(t.as_str())
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?.rows_affected();
        if n == 0 {
            return Err(self.unavailable_in_tx(&mut tx, t, id).await?);
        }
        self.record_command(&mut tx, t, id, "run_requested").await?;
        unit_of_work::stage_response(&mut tx, &()).await?;
        tx.commit()
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(())
    }
}
#[async_trait]
impl JobReadModel for Postgres {
    async fn list(&self, t: &JobOwner, p: Page) -> Result<Value> {
        let t = t.as_str();
        let (page, size) = p.bounds();
        let q = format!("%{}%", p.keyword.unwrap_or_default());
        let total: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM platform_kernel.flare_jobs WHERE tenant_id=$1 AND name ILIKE $2",
        )
        .bind(t)
        .bind(&q)
        .fetch_one(&self.pool)
        .await
        .map_err(flare_admin_kernel::persistence::map_error)?;
        let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(j)-'tenant_ref' FROM platform_kernel.flare_jobs j WHERE tenant_id=$1 AND name ILIKE $2 ORDER BY created_at DESC,id DESC LIMIT $3 OFFSET $4")
            .bind(t)
            .bind(q)
            .bind(size)
            .bind((page-1)*size)
            .fetch_all(&self.pool)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
    }
    async fn runs(&self, t: &JobOwner, id: &str, p: Page) -> Result<Value> {
        let (page, size) = p.bounds();
        let t = t.as_str();
        let total: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM platform_kernel.flare_job_runs WHERE tenant_id=$1 AND job_id=$2",
        )
        .bind(t)
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .map_err(flare_admin_kernel::persistence::map_error)?;
        let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(r) FROM platform_kernel.flare_job_runs r WHERE tenant_id=$1 AND job_id=$2 ORDER BY started_at DESC LIMIT $3 OFFSET $4")
            .bind(t)
            .bind(id)
            .bind(size)
            .bind((page-1)*size)
            .fetch_all(&self.pool)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
    }
    async fn detail(&self, t: &JobOwner, id: &str) -> Result<Value> {
        sqlx::query_scalar(
            "SELECT to_jsonb(j)-'tenant_ref' FROM platform_kernel.flare_jobs j WHERE tenant_id=$1 AND id=$2",
        )
        .bind(t.as_str())
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(flare_admin_kernel::persistence::map_error)?
        .ok_or(Error::NotFound)
    }
}
#[async_trait]
impl ExecutionRepository for Postgres {
    async fn claim(&self) -> Result<Option<Claim>> {
        // Global sweep keeps its original complete scope. It never subsequently
        // acquires a Catalog parent or a job row; commit before starting claim.
        // Therefore maintenance survives a later claim error or cancellation.
        let mut maintenance = self.write_tx().await?;
        let expired = sqlx::query("WITH expired AS (SELECT id FROM platform_kernel.flare_job_runs WHERE status='running' AND lease_until<ms_now() ORDER BY lease_until,id LIMIT 256 FOR UPDATE SKIP LOCKED) UPDATE platform_kernel.flare_job_runs r SET status='timed_out',finished_at=ms_now(),output='{\"error\":\"worker lease expired\"}' FROM expired WHERE r.id=expired.id RETURNING r.id,r.tenant_id,r.job_id,r.handler")
            .fetch_all(&mut *maintenance)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        if let Some(evidence) = &self.run_evidence {
            for row in expired {
                let claim = Claim {
                    run_id: row.get("id"),
                    job_id: row.get("job_id"),
                    owner: JobOwner::from_stored(row.get("tenant_id"))?,
                    handler: row.get("handler"),
                    params: json!({}),
                };
                evidence
                    .finished(
                        &mut flare_admin_kernel::InTx::of(&mut maintenance),
                        &claim,
                        "timed_out",
                    )
                    .await?;
            }
        }
        maintenance
            .commit()
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;

        let mut tx = self.write_tx().await?;
        // One non-locking statement snapshot preserves manual-first selection.
        // A server cursor avoids materializing all hints or inventing a query cap.
        // Each hint is revalidated under current READ COMMITTED state below.
        sqlx::query("DECLARE flare_kernel_claim_candidates NO SCROLL CURSOR FOR SELECT j.id,j.tenant_id FROM platform_kernel.flare_jobs j WHERE (j.tenant_id='*' OR EXISTS(SELECT 1 FROM platform_catalog_read.tenants t WHERE t.id=j.tenant_id AND t.is_active)) AND (j.run_requested OR (j.enabled AND j.next_run_at<=ms_now())) AND j.lease_until<ms_now() ORDER BY j.run_requested DESC,j.next_run_at")
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        let row = loop {
            // FETCH precedes SAVEPOINT so rollback cannot rewind this hint.
            let hint = sqlx::query("FETCH NEXT FROM flare_kernel_claim_candidates")
                .fetch_optional(&mut *tx)
                .await
                .map_err(flare_admin_kernel::persistence::map_error)?;
            let Some(hint) = hint else {
                sqlx::query("CLOSE flare_kernel_claim_candidates")
                    .execute(&mut *tx)
                    .await
                    .map_err(flare_admin_kernel::persistence::map_error)?;
                tx.commit()
                    .await
                    .map_err(flare_admin_kernel::persistence::map_error)?;
                return Ok(None);
            };
            let hint_id: String = hint.get("id");
            let hint_tenant: String = hint.get("tenant_id");
            let owner = JobOwner::from_stored(&hint_tenant)?;
            self.require_tenant_fence(&owner)?;
            sqlx::query("SAVEPOINT flare_kernel_claim_candidate")
                .execute(&mut *tx)
                .await
                .map_err(flare_admin_kernel::persistence::map_error)?;
            if !self.lock_active_claim_parent(&mut tx, &owner).await? {
                Self::discard_candidate(&mut tx).await?;
                continue;
            }
            // Parent SHARE/SKIP first, then exact job UPDATE/SKIP; recheck owner,
            // enabled/manual/due state and the lease on the actual locked row.
            let row = sqlx::query("SELECT j.* FROM platform_kernel.flare_jobs j WHERE j.id=$1 AND j.tenant_id=$2 AND (j.run_requested OR (j.enabled AND j.next_run_at<=ms_now())) AND j.lease_until<ms_now() FOR UPDATE OF j SKIP LOCKED")
                .bind(&hint_id).bind(&hint_tenant)
                .fetch_optional(&mut *tx)
                .await
                .map_err(flare_admin_kernel::persistence::map_error)?;
            if let Some(row) = row {
                // Retain both locks in the outer TX through either run INSERT.
                sqlx::query("RELEASE SAVEPOINT flare_kernel_claim_candidate")
                    .execute(&mut *tx)
                    .await
                    .map_err(flare_admin_kernel::persistence::map_error)?;
                sqlx::query("CLOSE flare_kernel_claim_candidates")
                    .execute(&mut *tx)
                    .await
                    .map_err(flare_admin_kernel::persistence::map_error)?;
                break row;
            }
            Self::discard_candidate(&mut tx).await?;
        };
        let id: String = row.get("id");
        let tenant: String = row.get("tenant_id");
        // Validate before committing a lease; malformed ownership must never strand a run.
        let owner = JobOwner::from_stored(&tenant)?;
        let handler: String = row.get("handler");
        let params: Value = row.get("params");
        let cron: String = row.get("cron");
        let manual: bool = row.get("run_requested");
        let run_id = uuid::Uuid::new_v4().to_string();
        // A row with an unparsable cron (seeded outside the API) must not poison every tick:
        // disable it, leave a failed run explaining why, and let the other jobs proceed.
        let next = match next_run(&cron) {
            Ok(next) => next,
            Err(e) => {
                sqlx::query("UPDATE platform_kernel.flare_jobs SET enabled=FALSE,run_requested=FALSE WHERE id=$1")
                    .bind(&id)
                    .execute(&mut *tx)
                    .await
                    .map_err(flare_admin_kernel::persistence::map_error)?;
                sqlx::query("INSERT INTO platform_kernel.flare_job_runs(id,tenant_id,job_id,handler,params,status,trigger_source,lease_until,finished_at,output) VALUES($1,$2,$3,$4,$5,'failed',$6,ms_now(),ms_now(),$7)")
                    .bind(&run_id)
                    .bind(&tenant)
                    .bind(&id)
                    .bind(&handler)
                    .bind(&params)
                    .bind(if manual { "manual" } else { "schedule" })
                    .bind(serde_json::json!({"error": e.to_string()}))
                    .execute(&mut *tx)
                    .await
                    .map_err(flare_admin_kernel::persistence::map_error)?;
                if let Some(evidence) = &self.run_evidence {
                    let claim = Claim {
                        job_id: id.clone(),
                        owner: owner.clone(),
                        handler: handler.clone(),
                        params: json!({}),
                        run_id: run_id.clone(),
                    };
                    let mut port = flare_admin_kernel::InTx::of(&mut tx);
                    evidence.started(&mut port, &claim).await?;
                    evidence.finished(&mut port, &claim, "failed").await?;
                }
                tx.commit()
                    .await
                    .map_err(flare_admin_kernel::persistence::map_error)?;
                tracing::error!(job=%id,cron=%cron,error=%e,"job disabled: invalid cron");
                return Ok(None);
            }
        };
        sqlx::query("UPDATE platform_kernel.flare_jobs SET lease_token=$2,lease_until=ms_now()+90000,run_requested=FALSE,next_run_at=$3 WHERE id=$1")
            .bind(&id)
            .bind(&run_id)
            .bind(next)
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        sqlx::query("INSERT INTO platform_kernel.flare_job_runs(id,tenant_id,job_id,handler,params,status,trigger_source,lease_until) VALUES($1,$2,$3,$4,$5,'running',$6,ms_now()+90000)")
            .bind(&run_id)
            .bind(&tenant)
            .bind(&id)
            .bind(&handler)
            .bind(&params)
            .bind(if manual{"manual"}else{"schedule"})
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        let claim = Claim {
            job_id: id,
            owner,
            handler,
            params,
            run_id,
        };
        if let Some(evidence) = &self.run_evidence {
            evidence
                .started(&mut flare_admin_kernel::InTx::of(&mut tx), &claim)
                .await?;
        }
        tx.commit()
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(Some(claim))
    }
    async fn finish(&self, claim: &Claim, outcome: Outcome) -> Result<()> {
        self.require_tenant_fence(&claim.owner)?;
        let (status, output) = outcome.persisted();
        let mut tx = self.write_tx().await?;
        if !self.lock_existing_parent(&mut tx, &claim.owner).await? {
            // A completed purge/missing parent must not resurrect a run. Match
            // the old terminal no-effect boundary, not a broad error fallback.
            tx.commit()
                .await
                .map_err(flare_admin_kernel::persistence::map_error)?;
            return Ok(());
        }
        let n=sqlx::query("UPDATE platform_kernel.flare_jobs SET lease_until=0,lease_token=NULL WHERE id=$1 AND lease_token=$2 AND lease_until>ms_now() AND tenant_id=$3")
            .bind(&claim.job_id)
            .bind(&claim.run_id)
            .bind(claim.owner.as_str())
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?.rows_affected();
        if n == 1 {
            sqlx::query("UPDATE platform_kernel.flare_job_runs SET status=$2,output=$3,finished_at=ms_now() WHERE id=$1 AND status='running' AND tenant_id=$4")
            .bind(&claim.run_id)
            .bind(status)
            .bind(output)
            .bind(claim.owner.as_str())
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
            if let Some(evidence) = &self.run_evidence {
                evidence
                    .finished(&mut flare_admin_kernel::InTx::of(&mut tx), claim, status)
                    .await?;
            }
        }
        tx.commit()
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(())
    }
}

impl Postgres {
    async fn write_tx(&self) -> Result<Transaction<'static, Pg>> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        // Preserve existing isolation admission. Catalog borrowed parent seams
        // reject non-RC without SET; global jobs retain their existing policy.
        let limits = sqlx::query(
            "SELECT pg_catalog.set_config('lock_timeout',
               (CASE WHEN l.setting::bigint=0 THEN $1::bigint
                 ELSE LEAST(l.setting::bigint,$1::bigint) END)::text || 'ms',true),
               pg_catalog.set_config('statement_timeout',
               (CASE WHEN s.setting::bigint=0 THEN $2::bigint
                 ELSE LEAST(s.setting::bigint,$2::bigint) END)::text || 'ms',true)
             FROM pg_catalog.pg_settings l CROSS JOIN pg_catalog.pg_settings s
             WHERE l.name='lock_timeout' AND s.name='statement_timeout'
               AND l.unit='ms' AND s.unit='ms'",
        )
        .bind(LOCK_WAIT_MS)
        .bind(STATEMENT_MS)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| Error::Unavailable)?;
        if limits.is_none() {
            return Err(Error::Unavailable);
        }
        Ok(tx)
    }

    /// Unattached repositories still support reads and true platform jobs.
    /// Named tenant writers fail closed before acquire; claim checks each hint.
    /// Composition attaches Catalog before either path can write tenant rows.
    pub fn new(pool: sqlx::PgPool) -> Self {
        Self {
            pool,
            tenant_parent: None,
            run_evidence: None,
            command_evidence: None,
        }
    }

    pub fn with_tenant_parent(mut self, fence: Arc<dyn TenantParentFence>) -> Self {
        self.tenant_parent = Some(fence);
        self
    }

    pub fn with_command_evidence(mut self, evidence: Arc<dyn JobCommandEvidence>) -> Self {
        self.command_evidence = Some(evidence);
        self
    }

    async fn record_command(
        &self,
        tx: &mut Transaction<'_, Pg>,
        owner: &JobOwner,
        job_id: &str,
        action: &'static str,
    ) -> Result<()> {
        if let Some(evidence) = &self.command_evidence {
            evidence
                .record(&mut crate::InTx::of(tx), owner, job_id, action)
                .await?;
        }
        Ok(())
    }

    pub fn with_run_evidence(mut self, evidence: Arc<dyn run_evidence::RunEvidence>) -> Self {
        self.run_evidence = Some(evidence);
        self
    }

    fn require_tenant_fence(&self, owner: &JobOwner) -> Result<()> {
        if matches!(owner, JobOwner::Tenant(_)) && self.tenant_parent.is_none() {
            return Err(Error::Unavailable);
        }
        Ok(())
    }

    async fn lock_existing_parent(
        &self,
        tx: &mut Transaction<'_, Pg>,
        owner: &JobOwner,
    ) -> Result<bool> {
        match owner {
            JobOwner::Platform => Ok(true),
            JobOwner::Tenant(tenant) => {
                self.tenant_parent
                    .as_ref()
                    .ok_or(Error::Unavailable)?
                    .lock_existing(&mut flare_admin_kernel::InTx::of(tx), tenant)
                    .await
            }
        }
    }

    async fn lock_active_claim_parent(
        &self,
        tx: &mut Transaction<'_, Pg>,
        owner: &JobOwner,
    ) -> Result<bool> {
        match owner {
            JobOwner::Platform => Ok(true),
            JobOwner::Tenant(tenant) => {
                self.tenant_parent
                    .as_ref()
                    .ok_or(Error::Unavailable)?
                    .lock_active_claim_candidate(&mut flare_admin_kernel::InTx::of(tx), tenant)
                    .await
            }
        }
    }

    async fn discard_candidate(tx: &mut Transaction<'_, Pg>) -> Result<()> {
        // Real PostgreSQL rollback releases candidate parent/child row locks.
        // The previously fetched cursor position remains advanced.
        sqlx::query("ROLLBACK TO SAVEPOINT flare_kernel_claim_candidate")
            .execute(&mut **tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        sqlx::query("RELEASE SAVEPOINT flare_kernel_claim_candidate")
            .execute(&mut **tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(())
    }

    async fn unavailable_in_tx(
        &self,
        tx: &mut Transaction<'_, Pg>,
        t: &JobOwner,
        id: &str,
    ) -> Result<Error> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM platform_kernel.flare_jobs WHERE tenant_id=$1 AND id=$2)",
        )
        .bind(t.as_str())
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(if exists {
            Error::Conflict("error.job.busy".into())
        } else {
            Error::NotFound
        })
    }
}
