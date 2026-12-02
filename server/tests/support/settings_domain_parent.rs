//! Test composition only: real Catalog parent delegation, no copied parent SQL.
//! The production root module is private. These bridges do not prove its factory/HTTP wiring.
use flare_admin_kernel::api::{Error, Result};
use flare_admin_tenancy::api::{TenantParentError, tenant_parent};

pub struct CatalogParentGuard;

#[async_trait::async_trait]
impl flare_admin_settings::api::TenantParentGuard for CatalogParentGuard {
    async fn lock_existing_parent(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        tenant_id: &str,
    ) -> Result<()> {
        tenant_parent::lock_existing_tenant(tx, tenant_id)
            .await
            .map_err(|error| match error {
                TenantParentError::Missing => Error::NotFound,
                TenantParentError::NotReadCommitted => {
                    Error::bad("settings parent guard requires READ COMMITTED")
                }
                TenantParentError::Unavailable => Error::Unavailable,
            })
    }
}

#[async_trait::async_trait]
impl flare_admin_iam::api::TenantParentGuard for CatalogParentGuard {
    async fn lock_existing_parent(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        tenant_id: &str,
    ) -> Result<()> {
        tenant_parent::lock_existing_tenant(tx, tenant_id)
            .await
            .map_err(|error| match error {
                TenantParentError::Missing => Error::bad("error.record.referenced"),
                TenantParentError::NotReadCommitted => {
                    Error::bad("login domain parent guard requires READ COMMITTED")
                }
                TenantParentError::Unavailable => Error::Unavailable,
            })
    }
}
