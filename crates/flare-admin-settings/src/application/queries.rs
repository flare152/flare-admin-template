use super::*;
pub struct QueryHandler<R>(pub R);
impl<R: SettingsReadModel> QueryHandler<R> {
    pub async fn get(&self, scope: Option<&str>) -> Result<Snapshot> {
        let (global, global_revision) = self.0.get(None).await?;
        let inherited = Effective::default();
        if let Some(t) = scope {
            let inherited = inherited.overlay(&global);
            let (overrides, revision) = self.0.get(Some(t)).await?;
            Ok(Snapshot {
                effective: inherited.clone().overlay(&overrides),
                inherited,
                overrides,
                revision,
            })
        } else {
            Ok(Snapshot {
                effective: inherited.clone().overlay(&global),
                inherited,
                overrides: global,
                revision: global_revision,
            })
        }
    }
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
