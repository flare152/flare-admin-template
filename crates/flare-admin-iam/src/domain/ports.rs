//! Outbound ports of the IAM context.
use async_trait::async_trait;
use flare_admin_kernel::Result;
use flare_admin_kernel::resources::TenantResources;
use serde_json::Value;
use std::sync::Arc;

use super::aggregate::rbac::permission_catalog::PermissionCatalog;

/// What the host injects into IAM: its permission catalog and its extension ports. The host
/// builds it once at startup and passes clones to every IAM handler that reads them.
#[derive(Clone)]
pub struct IamHost {
    pub catalog: Arc<PermissionCatalog>,
    /// The resources a tenant owns; a tenant session carries their ids
    /// (`flare_admin_kernel::api::resources::NoResources` when the host owns none).
    pub resources: Arc<dyn TenantResources>,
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
