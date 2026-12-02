use super::*;

pub struct CommandHandler<R>(pub R);

impl<R: DomainRepository> CommandHandler<R> {
    pub async fn replace_domains(
        &self,
        bindings: Vec<DomainBinding>,
        deployment: &Deployment,
    ) -> Result<()> {
        if deployment.mode == AppMode::Single {
            return Err(flare_admin_kernel::Error::Forbidden);
        }
        if bindings.len() > 1000 {
            return Err(flare_admin_kernel::Error::bad("error.domain.limit"));
        }
        let mut seen = std::collections::HashSet::new();
        for b in &bindings {
            b.validate()?;
            if deployment.entry_hosts.contains(&b.hostname) || !seen.insert(&b.hostname) {
                return Err(flare_admin_kernel::Error::bad("error.domain.duplicate"));
            }
        }
        self.0.replace_domains(bindings).await
    }
}
