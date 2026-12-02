pub mod commands;
pub mod queries;
use crate::domain::{Category, Dictionary};
use async_trait::async_trait;
use flare_admin_kernel::{Result, TenantId};
use serde_json::Value;
#[async_trait]
pub trait DictionaryRepository: Send + Sync {
    async fn save(&self, t: &TenantId, id: Option<String>, entity: Dictionary) -> Result<String>;
    async fn delete(&self, t: &TenantId, id: &str) -> Result<()>;
}
#[async_trait]
pub trait DictionaryReadModel: Send + Sync {
    async fn list(&self, t: &TenantId, p: DictionaryFilter) -> Result<Value>;
    async fn detail(&self, t: &TenantId, id: &str, by_code: bool) -> Result<Value>;
    async fn options(&self, t: &TenantId, code: &str) -> Result<Vec<DictionaryOption>>;
    async fn count(&self, t: &TenantId) -> Result<i64>;
}

#[derive(serde::Deserialize, Default)]
pub struct DictionaryFilter {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub keyword: Option<String>,
    pub category_id: Option<String>,
    #[serde(default)]
    pub uncategorized: bool,
}
#[derive(serde::Serialize)]
pub struct DictionaryOption {
    pub label: String,
    pub label_i18n: flare_admin_kernel::localization::Translations,
    pub value: String,
}
#[async_trait]
pub trait CategoryRepository: Send + Sync {
    async fn save_category(
        &self,
        t: &TenantId,
        id: Option<String>,
        entity: Category,
    ) -> Result<String>;
    async fn delete_category(&self, t: &TenantId, id: &str) -> Result<()>;
}
#[async_trait]
pub trait CategoryReadModel: Send + Sync {
    async fn categories(&self, t: &TenantId) -> Result<Value>;
}
