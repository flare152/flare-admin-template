//! Scheduler run evidence borrows claim/finish transactions; effects borrow
//! their domain transaction. A global sweep partitions child evidence by tenant.
use super::super::postgres_write::events::{ResourceScope, Store};
use super::super::postgres_write::transaction::owned_by;
use crate::domain::events::Event;
use flare_admin_kernel::{
    Error, Result,
    scheduler::domain::{Claim, JobOwner},
};
use sqlx::{Postgres, Transaction};
use std::future::Future;

tokio::task_local! { static RUN: Claim; }
pub async fn scoped<F: Future>(claim: Claim, work: F) -> F::Output {
    RUN.scope(claim, work).await
}
pub fn current() -> Option<Claim> {
    RUN.try_with(Clone::clone).ok()
}

pub struct Evidence;
fn claim_tenant(claim: &Claim) -> Option<String> {
    match &claim.owner {
        JobOwner::Platform => None,
        JobOwner::Tenant(id) => Some(id.as_str().into()),
    }
}
async fn at(tx: &mut Transaction<'_, Postgres>) -> Result<i64> {
    sqlx::query_scalar("SELECT public.ms_now()")
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| Error::Unavailable)
}
#[async_trait::async_trait]
impl flare_admin_kernel::scheduler::infrastructure::run_evidence::RunEvidence for Evidence {
    async fn started(&self, tx: &mut Transaction<'_, Postgres>, claim: &Claim) -> Result<()> {
        let event = Event::JobStarted {
            request_id: format!("job:{}", claim.run_id),
            at_ms: at(tx).await?,
            scope: "platform".into(),
            job_id: claim.job_id.clone(),
            run_id: claim.run_id.clone(),
            handler: claim.handler.clone(),
            tenant_id: claim_tenant(claim),
        };
        insert(tx, &event, None).await
    }
    async fn finished(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        claim: &Claim,
        status: &str,
    ) -> Result<()> {
        let event = Event::JobFinished {
            request_id: format!("job:{}", claim.run_id),
            at_ms: at(tx).await?,
            scope: "platform".into(),
            job_id: claim.job_id.clone(),
            run_id: claim.run_id.clone(),
            handler: claim.handler.clone(),
            tenant_id: claim_tenant(claim),
            outcome: status.into(),
        };
        insert(tx, &event, None).await
    }
}
async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    event: &Event,
    owner: Option<&str>,
) -> Result<()> {
    let payload = serde_json::to_vec(event).map_err(|_| Error::Unavailable)?;
    Event::parse(&payload, &format!("flare.audit.v1.{}", event.scope()))?;
    Store::ingest_in(tx, event, event.tenant_id(), false, owner).await?;
    Ok(())
}
/// The running job's effect. A resource-scoped effect is recorded only when the host port
/// names `tenant` as the resource's owner.
pub async fn effect(
    tx: &mut Transaction<'static, Postgres>,
    tenant: Option<&str>,
    resource: Option<ResourceScope<'_>>,
    aggregate: &str,
    id: &str,
    action: &str,
    outcome: &str,
) -> Result<()> {
    let owner = owned_by(tx, resource.as_ref(), tenant).await?;
    let resource = resource.as_ref().map(|r| r.id);
    effect_resolved(
        tx,
        tenant,
        resource,
        owner.as_deref(),
        aggregate,
        id,
        action,
        outcome,
    )
    .await
}

/// [`effect`] once a resource's owner was read through the port.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn effect_resolved(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Option<&str>,
    resource: Option<&str>,
    owner: Option<&str>,
    aggregate: &str,
    id: &str,
    action: &str,
    outcome: &str,
) -> Result<()> {
    let Some(claim) = current() else {
        return Ok(());
    };
    if claim_tenant(&claim)
        .as_deref()
        .is_some_and(|own| Some(own) != tenant)
    {
        return Err(Error::Forbidden);
    }
    let event = Event::JobEffect {
        request_id: format!(
            "job:{}:tenant:{}",
            claim.run_id,
            tenant.unwrap_or("platform")
        ),
        at_ms: at(tx).await?,
        scope: resource.unwrap_or("platform").into(),
        job_id: claim.job_id,
        run_id: claim.run_id,
        handler: claim.handler,
        tenant_id: tenant.map(str::to_owned),
        aggregate: aggregate.into(),
        aggregate_id: id.into(),
        action: action.into(),
        outcome: outcome.into(),
    };
    insert(tx, &event, owner).await
}
