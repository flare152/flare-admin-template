use crate::domain::read_repo::SettingsReadModel;
use crate::domain::*;
use flare_admin_kernel::Result;

pub struct QueryHandler<R> {
    reads: R,
    defaults: Effective,
}

impl<R: SettingsReadModel> QueryHandler<R> {
    /// `defaults` are what an empty store returns; stored overrides apply on top.
    pub fn new(reads: R, defaults: SettingsDefaults) -> Self {
        Self {
            reads,
            defaults: defaults.into(),
        }
    }

    pub async fn get(&self, scope: Option<&str>) -> Result<Snapshot> {
        let (global, global_revision) = self.reads.get(None).await?;
        let inherited = self.defaults.clone();
        if let Some(t) = scope {
            let inherited = inherited.overlay(&global);
            let (overrides, revision) = self.reads.get(Some(t)).await?;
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;

    struct Empty;
    #[async_trait]
    impl SettingsReadModel for Empty {
        async fn get(&self, _scope: Option<&str>) -> Result<(Overrides, i64)> {
            Ok((Overrides::default(), 0))
        }
    }

    #[tokio::test]
    async fn an_empty_store_returns_the_host_defaults() {
        let handler = QueryHandler::new(Empty, crate::domain::tests::defaults());
        for scope in [None, Some("1001")] {
            let snapshot = handler.get(scope).await.unwrap();
            assert_eq!(snapshot.effective.site_name, "Host Console");
            assert_eq!(snapshot.effective.site_name_i18n["zh-CN"], "宿主控制台");
            assert_eq!(snapshot.inherited.login_title, "Sign in");
            assert_eq!(snapshot.revision, 0);
        }
    }
}
