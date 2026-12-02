pub mod commands;
pub mod queries;
use crate::domain::@@Entity@@;
use async_trait::async_trait;
use flare_admin_kernel::{Page, Result, TenantId};
use queries::{Record, RecordPage};
#[async_trait]
pub trait @@Entity@@Repository: Send + Sync {
    async fn create(&self, tenant: &TenantId, entity: @@Entity@@) -> Result<String>;
    async fn update(&self, tenant: &TenantId, id: &str, revision: i64, entity: @@Entity@@) -> Result<()>;
    async fn delete(&self, tenant: &TenantId, id: &str, revision: i64) -> Result<()>;
}
#[async_trait]
pub trait @@Entity@@ReadModel: Send + Sync {
    async fn list(&self, tenant: &TenantId, page: Page) -> Result<RecordPage>;
    async fn detail(&self, tenant: &TenantId, id: &str) -> Result<Record>;
}
