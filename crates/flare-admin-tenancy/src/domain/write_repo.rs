use super::aggregate::{CreateTenant, UpdateTenant};
use async_trait::async_trait;
use flare_admin_iam::api::Actor;
use flare_admin_kernel::Result;
use serde_json::Value;

/// Tenants: created with their owner, renamed, enabled or disabled. Each write authorizes the
/// actor and commits its effects in one transaction.
#[async_trait]
pub trait TenantRepository: Send + Sync {
    async fn create_tenant(&self, actor: &Actor, key: &str, input: CreateTenant) -> Result<Value>;
    async fn update_tenant(
        &self,
        actor: &Actor,
        tenant: &str,
        input: UpdateTenant,
    ) -> Result<Value>;
}
