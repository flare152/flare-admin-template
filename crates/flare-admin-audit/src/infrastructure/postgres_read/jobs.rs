//! Scheduler run evidence borrows claim/finish transactions; effects borrow
//! their domain transaction. A global sweep partitions child evidence by org.
use super::super::postgres_write::events::Store;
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
fn tenant(claim: &Claim) -> Option<String> {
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
            org_id: tenant(claim),
        };
        insert(tx, &event).await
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
            org_id: tenant(claim),
            outcome: status.into(),
        };
        insert(tx, &event).await
    }
}
async fn insert(tx: &mut Transaction<'_, Postgres>, event: &Event) -> Result<()> {
    let payload = serde_json::to_vec(event).map_err(|_| Error::Unavailable)?;
    Event::parse(&payload, &format!("flare.audit.v1.{}", event.scope()))?;
    Store::ingest_in(tx, event, event.org_id(), false).await?;
    Ok(())
}
pub async fn effect(
    tx: &mut Transaction<'_, Postgres>,
    org: Option<&str>,
    app: Option<&str>,
    aggregate: &str,
    id: &str,
    action: &str,
    outcome: &str,
) -> Result<()> {
    let Some(claim) = current() else {
        return Ok(());
    };
    if tenant(&claim)
        .as_deref()
        .is_some_and(|own| Some(own) != org)
    {
        return Err(Error::Forbidden);
    }
    let event = Event::JobEffect {
        request_id: format!("job:{}:org:{}", claim.run_id, org.unwrap_or("platform")),
        at_ms: at(tx).await?,
        scope: app.unwrap_or("platform").into(),
        job_id: claim.job_id,
        run_id: claim.run_id,
        handler: claim.handler,
        org_id: org.map(str::to_owned),
        aggregate: aggregate.into(),
        aggregate_id: id.into(),
        action: action.into(),
        outcome: outcome.into(),
    };
    insert(tx, &event).await
}
