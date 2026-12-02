//! Consumer-owned SQLx seam for Kernel scheduler tenant parents.
//! No Catalog dependency: the root supplies the concrete Catalog adapter.
use async_trait::async_trait;
use flare_admin_kernel::{Result, TenantId};
use sqlx::{Postgres, Transaction};

#[async_trait]
pub trait TenantParentFence: Send + Sync {
    /// Caller owns a fresh READ COMMITTED TX. Establish existence before child
    /// writes; false means the exact Catalog parent is absent. Inactive parents
    /// remain valid for corrective save/trigger/delete/terminal writes.
    /// Preserve the lock to outer commit/rollback; no pool/commit/network.
    async fn lock_existing(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        tenant: &TenantId,
    ) -> Result<bool>;

    /// Only for trusted claim candidate savepoints inside the owned claim TX.
    /// false means absent/inactive/busy. Caller rolls back that savepoint and
    /// MUST NOT use its guard for a later write; true is retained by RELEASE,
    /// followed by exact job SKIP and eligibility/owner/lease revalidation.
    /// This is not a transferable token or a top-level/savepoint detector.
    async fn lock_active_claim_candidate(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        tenant: &TenantId,
    ) -> Result<bool>;
}
