use async_trait::async_trait;
use flare_admin_iam::api::Actor;
use flare_admin_kernel::Result;
use serde_json::Value;

/// Tenants the actor may read.
#[async_trait]
pub trait TenantReadModel: Send + Sync {
    async fn tenants(&self, actor: &Actor, keyword: &str, limit: i64, offset: i64)
    -> Result<Value>;
    async fn tenant(&self, actor: &Actor, tenant: &str) -> Result<Value>;
}
