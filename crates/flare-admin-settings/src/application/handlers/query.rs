use crate::domain::read_repo::SettingsReadModel;
use crate::domain::*;
use flare_admin_kernel::Result;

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
}
