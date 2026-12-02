use super::*;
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
    pub async fn replace_domains(
        &self,
        bindings: Vec<DomainBinding>,
        deployment: &Deployment,
    ) -> Result<()> {
        if deployment.mode == AppMode::Single {
            return Err(flare_admin_kernel::Error::Forbidden);
        }
        if bindings.len() > 1000 {
            return Err(flare_admin_kernel::Error::bad("域名绑定最多 1000 项"));
        }
        let mut seen = std::collections::HashSet::new();
        for b in &bindings {
            b.validate()?;
            if deployment.entry_hosts.contains(&b.hostname) || !seen.insert(&b.hostname) {
                return Err(flare_admin_kernel::Error::bad("域名重复或与应用主入口冲突"));
            }
        }
        self.0.replace_domains(bindings).await
    }
}
