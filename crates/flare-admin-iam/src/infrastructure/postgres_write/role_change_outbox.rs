//! IAM's own outbox for role-change events: a version from an IAM sequence and the event row,
//! both in the caller's transaction. Consumers, if a host has any, read and acknowledge rows;
//! the retention job prunes acknowledged and expired ones.
use crate::domain::aggregate::rbac::permission_catalog::PermissionCatalog;
use crate::domain::ports::{IamHost, ProjectionOutbox, RoleGrants};
use flare_admin_kernel::resources::TenantResources;
use flare_admin_kernel::{Error, InTx, Result};
use serde_json::Value;
use std::sync::Arc;

struct RoleChangeOutbox;

impl IamHost {
    /// The host's catalog and ports, with role changes recorded in IAM's own outbox.
    pub fn new(
        catalog: Arc<PermissionCatalog>,
        resources: Arc<dyn TenantResources>,
        grants: Arc<dyn RoleGrants>,
    ) -> Self {
        Self {
            catalog,
            resources,
            grants,
            outbox: Arc::new(RoleChangeOutbox),
        }
    }
}

#[async_trait::async_trait]
impl ProjectionOutbox for RoleChangeOutbox {
    async fn next_version(&self, tx: &mut InTx<'_>) -> Result<i64> {
        sqlx::query_scalar("SELECT nextval('platform_iam.role_change_version')")
            .fetch_one(tx.connection())
            .await
            .map_err(|_| Error::Unavailable)
    }

    async fn insert_role_bundle(
        &self,
        tx: &mut InTx<'_>,
        version: i64,
        payload: &Value,
    ) -> Result<()> {
        sqlx::query("INSERT INTO platform_iam.role_change_events(version,payload) VALUES($1,$2)")
            .bind(version)
            .bind(payload)
            .execute(tx.connection())
            .await
            .map(|_| ())
            .map_err(|_| Error::Unavailable)
    }
}
