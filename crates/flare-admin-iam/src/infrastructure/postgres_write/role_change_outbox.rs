//! IAM's own outbox for role-change events: a version from an IAM sequence and the event row,
//! both in the caller's transaction. Consumers, if a host has any, read and acknowledge rows;
//! the retention job prunes acknowledged and expired ones.
use super::role_bundle::ProjectionOutbox;
use flare_admin_kernel::{Error, Result};
use serde_json::Value;

pub struct RoleChangeOutbox;

#[async_trait::async_trait]
impl ProjectionOutbox for RoleChangeOutbox {
    async fn next_version(&self, tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Result<i64> {
        sqlx::query_scalar("SELECT nextval('platform_iam.role_change_version')")
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| Error::Unavailable)
    }

    async fn insert_role_bundle(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        version: i64,
        payload: &Value,
    ) -> Result<()> {
        sqlx::query("INSERT INTO platform_iam.role_change_events(version,payload) VALUES($1,$2)")
            .bind(version)
            .bind(payload)
            .execute(&mut **tx)
            .await
            .map(|_| ())
            .map_err(|_| Error::Unavailable)
    }
}
