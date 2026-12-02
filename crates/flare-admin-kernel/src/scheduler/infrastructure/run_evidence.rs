//! Consumer-owned seam: an evidence writer borrows the scheduler's transaction.
//! Kernel knows run identity and terminal status, not Audit storage or HTTP actors.
use crate::{Result, scheduler::domain::Claim};
use sqlx::{Postgres, Transaction};

#[async_trait::async_trait]
pub trait RunEvidence: Send + Sync {
    async fn started(&self, tx: &mut Transaction<'_, Postgres>, claim: &Claim) -> Result<()>;
    async fn finished(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        claim: &Claim,
        status: &str,
    ) -> Result<()>;
}
