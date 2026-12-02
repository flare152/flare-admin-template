//! Read side of the settings context.
use super::*;
use async_trait::async_trait;
use flare_admin_kernel::Result;

#[async_trait]
pub trait SettingsReadModel: Send + Sync {
    async fn get(&self, scope: Option<&str>) -> Result<(Overrides, i64)>;
}
