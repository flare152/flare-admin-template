pub mod commands;
pub mod queries;
use crate::domain::*;
use async_trait::async_trait;
use flare_admin_kernel::Result;
#[async_trait]
pub trait SettingsRepository: Send + Sync {
    async fn save(&self, settings: Settings) -> Result<()>;
    async fn replace_domains(&self, bindings: Vec<DomainBinding>) -> Result<()>;
}
#[async_trait]
pub trait SettingsReadModel: Send + Sync {
    async fn get(&self, scope: Option<&str>) -> Result<(Overrides, i64)>;
    async fn domains(&self) -> Result<Vec<DomainBinding>>;
    async fn bound_tenant(&self, host: &str) -> Result<Option<Realm>>;
    async fn tenant_by_code(&self, code: &str) -> Result<Realm>;
}
