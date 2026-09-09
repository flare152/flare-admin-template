pub mod commands;
pub mod queries;
use crate::domain::Dictionary;
use async_trait::async_trait;
use flare_kernel::{Page, Result, TenantId};
use serde_json::Value;
#[async_trait]
pub trait DictionaryRepository: Send + Sync {
    async fn save(&self, t: &TenantId, id: Option<String>, entity: Dictionary) -> Result<String>;
    async fn delete(&self, t: &TenantId, id: &str) -> Result<()>;
}
#[async_trait]
pub trait DictionaryReadModel: Send + Sync {
    async fn list(&self, t: &TenantId, p: Page) -> Result<Value>;
    async fn detail(&self, t: &TenantId, id: &str, by_code: bool) -> Result<Value>;
    async fn count(&self, t: &TenantId) -> Result<i64>;
}
