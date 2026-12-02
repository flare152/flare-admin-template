//! Audit history is not live tenant data and is deliberately retained by tenant purge.
use crate::domain::TenantPurgeDisposition;
use flare_admin_kernel::{Result, TenantId};

/// The caller supplies its transaction for the context purge contract. This implementation
/// deliberately performs no SQL, takes no locks, and does not begin or commit a transaction.
/// R4-2e only defines this decision; R4-2f decides whether to call it while deleting a tenant.
pub async fn purge_tenant(
    _tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    _tenant: &TenantId,
) -> Result<TenantPurgeDisposition> {
    Ok(TenantPurgeDisposition::PreserveHistory)
}
