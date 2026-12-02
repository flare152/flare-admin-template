use crate::domain::write_repo::SettingsRepository;
use crate::domain::*;
use flare_admin_kernel::Result;

pub struct CommandHandler<R>(pub R);

impl<R: SettingsRepository> CommandHandler<R> {
    pub async fn save(
        &self,
        scope: Option<String>,
        values: Overrides,
        revision: i64,
    ) -> Result<()> {
        self.0.save(Settings::new(scope, values, revision)?).await
    }
}
