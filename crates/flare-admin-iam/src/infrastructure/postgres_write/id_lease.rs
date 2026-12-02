//! SQL/runtime wiring behind the framework-free canonical IAM ID seam.
use flare_admin_kernel::api::persistence::id_lease::{
    IdLeaseGuard, LeasedSnowflake, acquire_id_lease,
};
use std::sync::Arc;
pub const TARGET_SCHEMA: &str = include_str!("../../../resources/id-leases.sql");
struct Source(Arc<LeasedSnowflake>);
impl flare_admin_kernel::snowflake::IdSource for Source {
    fn is_retired(&self) -> bool {
        self.0.is_retired()
    }
    fn next_id_string(&self) -> flare_admin_kernel::Result<String> {
        self.0
            .next_id_string()
            .map_err(|_| flare_admin_kernel::Error::Unavailable)
    }
}
pub async fn initialize(pool: sqlx::PgPool) -> anyhow::Result<IdLeaseGuard> {
    let guard = acquire_id_lease(pool, "platform_iam.id_leases", 512, 1023).await?;
    flare_admin_kernel::snowflake::install_source(Arc::new(Source(guard.generator())))?;
    Ok(guard)
}
