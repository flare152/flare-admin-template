//! Outbound ports of the IAM context.
use async_trait::async_trait;
use flare_admin_kernel::Result;
use serde_json::Value;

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
