//! Catalog-owned scheduler existence/active fences.
//! Borrowed fresh READ COMMITTED transactions only: no pool/begin/commit/SET.
//! Existence KEY SHARE protects corrective writers against delete/key-change;
//! active SHARE also freezes is_active until the claim's final commit.
//! The claim helper deliberately permits the trusted candidate savepoint;
//! a false result is discarded with ROLLBACK TO before another candidate.
use sqlx::{Postgres, Transaction};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JobParentError {
    NotReadCommitted,
    Unavailable,
}

async fn read_committed(tx: &mut Transaction<'_, Postgres>) -> Result<(), JobParentError> {
    let isolation: String =
        sqlx::query_scalar("SELECT pg_catalog.current_setting('transaction_isolation')")
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| JobParentError::Unavailable)?;
    if isolation != "read committed" {
        return Err(JobParentError::NotReadCommitted);
    }
    Ok(())
}

pub async fn lock_existing(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: &str,
) -> Result<bool, JobParentError> {
    read_committed(tx).await?;
    let parent: Option<String> =
        sqlx::query_scalar("SELECT id FROM platform_catalog.tenants WHERE id=$1 FOR KEY SHARE")
            .bind(tenant_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|_| JobParentError::Unavailable)?;
    Ok(parent.is_some())
}

pub async fn lock_active_claim_candidate(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: &str,
) -> Result<bool, JobParentError> {
    read_committed(tx).await?;
    let active: Option<bool> = sqlx::query_scalar(
        "SELECT is_active FROM platform_catalog.tenants WHERE id=$1 FOR SHARE SKIP LOCKED",
    )
    .bind(tenant_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| JobParentError::Unavailable)?;
    Ok(active == Some(true))
}
