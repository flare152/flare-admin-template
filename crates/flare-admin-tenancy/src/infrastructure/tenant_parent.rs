//! Catalog-owned existence fence for tenant-scoped child insertion/rebinding.
//!
//! The caller owns a fresh, top-level READ COMMITTED transaction and calls this
//! before taking any child/owner/global-clock lock. The acquired KEY SHARE lock
//! must remain in that transaction until its final commit or rollback. Do not
//! roll back a containing savepoint and then continue a guarded child write.
//! No pool, begin, commit, isolation change, GUC change, or external effect.
//!
//! This protects parent existence against DELETE/key-changing UPDATE only. It
//! does not freeze is_active, runtime status, mapping, or Live/Test key mode.

use sqlx::{Postgres, Transaction};

/// Fixed categories, deliberately without SQL/driver/input diagnostics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TenantParentError {
    Missing,
    NotReadCommitted,
    Unavailable,
}

pub async fn lock_existing_tenant(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: &str,
) -> Result<(), TenantParentError> {
    let isolation: String =
        sqlx::query_scalar("SELECT pg_catalog.current_setting('transaction_isolation')")
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| TenantParentError::Unavailable)?;
    if isolation != "read committed" {
        return Err(TenantParentError::NotReadCommitted);
    }
    // Preserve the caller's bound value. IAM's historical identifier policy is
    // not Kernel's numeric-only identifier policy; this fence adds neither a
    // new normalization rule nor an active/status predicate.
    let parent: Option<String> =
        sqlx::query_scalar("SELECT id FROM platform_catalog.tenants WHERE id=$1 FOR KEY SHARE")
            .bind(tenant_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|_| TenantParentError::Unavailable)?;
    if parent.is_none() {
        return Err(TenantParentError::Missing);
    }
    Ok(())
}
