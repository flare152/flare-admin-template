use flare_admin_iam::api::{IamHost, IamKeys, NoRoleGrants, PermissionCatalog, role_bundle};
use flare_admin_kernel::api::resources::NoResources;
use std::sync::Arc;

/// The template's permission catalog, exported from the route table (`make contract`).
pub const PERMISSION_CATALOG: &str =
    include_str!("../../../../contracts/admin/permissions.catalog.json");

/// IAM's host: the template's own catalog and the no-op extension ports (the template owns no
/// tenant resources). Built once per process.
pub fn host() -> anyhow::Result<IamHost> {
    Ok(IamHost {
        catalog: Arc::new(PermissionCatalog::parse(PERMISSION_CATALOG)?),
        resources: Arc::new(NoResources),
        grants: Arc::new(NoRoleGrants),
    })
}

pub struct RoleBundlePublisher {
    pub pool: sqlx::PgPool,
    pub keys: Arc<IamKeys>,
}

#[async_trait::async_trait]
impl flare_admin_iam::api::RoleBundlePublisher for RoleBundlePublisher {
    async fn publish(&self, force: bool) -> flare_admin_kernel::api::Result<serde_json::Value> {
        let outbox = flare_admin_iam::api::RoleChangeOutbox;
        role_bundle::publish(&self.pool, &self.keys, &outbox, force).await
    }
}

pub struct Retention(pub sqlx::PgPool);

#[async_trait::async_trait]
impl flare_admin_iam::api::RetentionPort for Retention {
    async fn prune(&self) -> flare_admin_kernel::api::Result<serde_json::Value> {
        let attempts = flare_admin_iam::api::prune_login_attempts(&self.0).await?;
        let sessions = flare_admin_iam::api::prune_staff_sessions(&self.0).await?;
        let events = flare_admin_iam::api::prune_role_change_events(&self.0).await?;
        Ok(
            serde_json::json!({"login_attempts": attempts, "sessions": sessions, "role_change_events": events}),
        )
    }
}
