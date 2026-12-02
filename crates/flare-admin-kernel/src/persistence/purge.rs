//! Context-owned deletion implementation. R4-2e defines it; R4-2f wires the caller.
use crate::persistence::map_error;
use crate::{Result, TenantId};

/// Purges only this validated business tenant's live Kernel data in the caller's transaction.
/// Does not begin/commit a transaction, touch IAM domains, global jobs/settings, or erase the
/// private scope-migration audit evidence for jobs/runs subsequently promoted to `*`.
pub async fn purge_tenant(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant: &TenantId,
) -> Result<()> {
    sqlx::query("DELETE FROM platform_kernel.flare_job_runs WHERE tenant_id=$1")
        .bind(tenant.as_str())
        .execute(&mut **tx)
        .await
        .map_err(map_error)?;
    sqlx::query("DELETE FROM platform_kernel.flare_jobs WHERE tenant_id=$1")
        .bind(tenant.as_str())
        .execute(&mut **tx)
        .await
        .map_err(map_error)?;
    sqlx::query("DELETE FROM platform_kernel.flare_settings WHERE tenant_id=$1")
        .bind(tenant.as_str())
        .execute(&mut **tx)
        .await
        .map_err(map_error)?;
    Ok(())
}
