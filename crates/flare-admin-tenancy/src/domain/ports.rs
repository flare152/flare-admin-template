//! What the host may add to tenant lifecycle writes.
use async_trait::async_trait;
use flare_admin_kernel::{InTx, Result};

/// Called inside the tenant write's transaction, after the change and before COMMIT, so the
/// host's own rows (for example the resources a tenant owns) follow the tenant atomically. An
/// error rolls the whole write back. The host keeps its rows in its own schema, with no
/// foreign key into the tenancy schema; it fences the parent with
/// `tenant_parent::lock_existing_tenant` instead. No remote call inside (C14).
#[async_trait]
pub trait TenantHook: Send + Sync {
    /// The tenant was suspended (`active == false`) or resumed.
    async fn activity_changed(&self, tx: &mut InTx<'_>, tenant: &str, active: bool) -> Result<()>;
}

/// No host rows follow a tenant.
pub struct NoTenantHook;

#[async_trait]
impl TenantHook for NoTenantHook {
    async fn activity_changed(
        &self,
        _tx: &mut InTx<'_>,
        _tenant: &str,
        _active: bool,
    ) -> Result<()> {
        Ok(())
    }
}
