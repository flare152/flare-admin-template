//! Consumer-owned seam: an evidence writer borrows the scheduler's transaction.
//! Kernel knows run identity and terminal status, not Audit storage or HTTP actors.
use crate::{InTx, Result, scheduler::domain::Claim};

#[async_trait::async_trait]
pub trait RunEvidence: Send + Sync {
    async fn started(&self, tx: &mut InTx<'_>, claim: &Claim) -> Result<()>;
    async fn finished(&self, tx: &mut InTx<'_>, claim: &Claim, status: &str) -> Result<()>;
}
