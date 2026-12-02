use super::*;

pub struct QueryHandler<R>(pub R);

impl<R: DomainReadModel> QueryHandler<R> {
    pub async fn domains(&self) -> Result<Vec<DomainBinding>> {
        self.0.domains().await
    }

    pub async fn realm(&self, host: &str, d: &Deployment) -> Result<Realm> {
        let host = normalize_host(host)?;
        if d.mode == AppMode::Multi
            && let Some(r) = self.0.bound_tenant(&host).await?
        {
            return Ok(r);
        }
        if !d.entry_hosts.contains(&host) {
            return Err(flare_admin_kernel::Error::NotFound);
        }
        self.0.tenant_by_code(&d.default_tenant_code).await
    }
}
