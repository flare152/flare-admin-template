//! Outbound ports of the IAM context.
use async_trait::async_trait;
use flare_admin_kernel::resources::TenantResources;
use flare_admin_kernel::{InTx, Result};
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::Arc;

use super::aggregate::staff_authority::StaffAuthority;

use super::aggregate::rbac::permission_catalog::PermissionCatalog;

/// What the host injects into IAM: its permission catalog and its extension ports. The host
/// builds it once at startup and passes clones to every IAM handler that reads them.
#[derive(Clone)]
pub struct IamHost {
    pub catalog: Arc<PermissionCatalog>,
    /// The resources a tenant owns; a tenant session carries their ids
    /// (`flare_admin_kernel::api::resources::NoResources` when the host owns none).
    pub resources: Arc<dyn TenantResources>,
    /// Permission codes the host grants tenant roles beyond the catalog ([`NoRoleGrants`]
    /// when it grants none).
    pub grants: Arc<dyn RoleGrants>,
}

/// Role grants the host owns beyond the catalog codes (for example operations of installed
/// extensions). Read inside the caller's transaction. Platform roles receive none.
#[async_trait]
pub trait RoleGrants: Send + Sync {
    /// The extra codes the tenant's `roles` hold together.
    async fn codes(
        &self,
        tx: &mut InTx<'_>,
        tenant: &str,
        roles: &[String],
    ) -> Result<BTreeSet<String>>;
    /// Refuses assigning `role` when its extra grants are not delegable by `assigner` (their
    /// catalog authority; the port reads the assigner's own extra grants from its role ids).
    async fn check_assignable(
        &self,
        tx: &mut InTx<'_>,
        role: &str,
        assigner: &StaffAuthority,
    ) -> Result<()>;
}

/// No extra grants: roles hold catalog codes only and every role is assignable on catalog
/// grounds alone.
pub struct NoRoleGrants;

#[async_trait]
impl RoleGrants for NoRoleGrants {
    async fn codes(
        &self,
        _tx: &mut InTx<'_>,
        _tenant: &str,
        _roles: &[String],
    ) -> Result<BTreeSet<String>> {
        Ok(BTreeSet::new())
    }
    async fn check_assignable(
        &self,
        _tx: &mut InTx<'_>,
        _role: &str,
        _assigner: &StaffAuthority,
    ) -> Result<()> {
        Ok(())
    }
}

#[async_trait]
pub trait CaptchaProvider: Send + Sync {
    async fn verify(&self, token: Option<&str>) -> Result<()>;
}

/// Consumer-owned publication seam. The implementation owns compilation and publication
/// infrastructure; IAM jobs do not import the composition binary or Catalog.
#[async_trait::async_trait]
pub trait RoleBundlePublisher: Send + Sync {
    async fn publish(&self, force: bool) -> Result<Value>;
}

/// IAM's own retention, executed by the host's storage adapter.
#[async_trait::async_trait]
pub trait RetentionPort: Send + Sync {
    async fn prune(&self) -> Result<Value>;
}
