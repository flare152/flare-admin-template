pub mod commands;
pub mod queries;
use crate::domain::Asset;
use async_trait::async_trait;
use flare_admin_kernel::{Page, Result, TenantId};
use queries::{Record, RecordPage};
#[async_trait]
pub trait AssetRepository: Send + Sync {
    async fn create(&self, tenant: &TenantId, entity: Asset) -> Result<String>;
    async fn update(&self, tenant: &TenantId, id: &str, revision: i64, entity: Asset)
    -> Result<()>;
    async fn delete(&self, tenant: &TenantId, id: &str, revision: i64) -> Result<()>;
}
#[async_trait]
pub trait AssetReadModel: Send + Sync {
    async fn list(&self, tenant: &TenantId, page: Page) -> Result<RecordPage>;
    async fn detail(&self, tenant: &TenantId, id: &str) -> Result<Record>;
}
