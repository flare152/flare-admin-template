pub mod commands;
pub mod queries;
use crate::domain::{FileAsset, FileName};
use async_trait::async_trait;
use flare_admin_kernel::{Page, Result, TenantId};
use serde_json::Value;
pub struct Download {
    pub name: String,
    pub bytes: Vec<u8>,
}
#[async_trait]
pub trait FileRepository: Send + Sync {
    async fn insert(&self, t: &TenantId, actor: &str, file: FileAsset) -> Result<String>;
    async fn rename(&self, t: &TenantId, id: &str, name: FileName) -> Result<()>;
    async fn delete(&self, t: &TenantId, id: &str) -> Result<()>;
}
#[async_trait]
pub trait FileReadModel: Send + Sync {
    async fn list(&self, t: &TenantId, p: Page) -> Result<Value>;
    async fn detail(&self, t: &TenantId, id: &str) -> Result<Value>;
    async fn download(&self, t: &TenantId, id: &str) -> Result<Download>;
}
