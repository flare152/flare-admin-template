//! Write side of the settings context.
use super::*;
use async_trait::async_trait;
use flare_admin_kernel::Result;

#[async_trait]
pub trait SettingsRepository: Send + Sync {
    async fn save(&self, settings: Settings) -> Result<()>;
}
