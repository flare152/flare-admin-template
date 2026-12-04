use crate::domain::aggregate::login_domains::*;
use crate::domain::read_repo::DomainReadModel;
use crate::domain::write_repo::DomainRepository;
use async_trait::async_trait;
use flare_admin_kernel::persistence::{map_error, unit_of_work};
use flare_admin_kernel::{Error, InTx, Result};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone)]
pub struct Postgres {
    pub pool: sqlx::PgPool,
}

/// Consumer seam in the caller's transaction (`InTx`). Domain/application stays framework-free.
/// The actual provider owns Catalog parent SQL and borrows this exact transaction.
#[async_trait]
pub trait TenantParentGuard: Send + Sync {
    /// Retain the parent's KEY SHARE lock through the caller's final commit/rollback.
    /// Require READ COMMITTED; protect existence only, not active/admission status.
    /// No hidden acquire, begin/commit, SET, child SQL or network effect.
    async fn lock_existing_parent(&self, tx: &mut InTx<'_>, tenant_id: &str) -> Result<()>;
}

/// Single configured write path. Bare new() fails closed before acquiring a connection.
/// The read-only Postgres adapter intentionally has no DomainRepository implementation.
#[derive(Clone)]
pub struct Writer {
    pool: sqlx::PgPool,
    parent_guard: Option<Arc<dyn TenantParentGuard>>,
}

impl Writer {
    pub fn new(pool: sqlx::PgPool) -> Self {
        Self {
            pool,
            parent_guard: None,
        }
    }

    pub fn with_tenant_parent_guard(mut self, guard: Arc<dyn TenantParentGuard>) -> Self {
        self.parent_guard = Some(guard);
        self
    }
}

#[async_trait]
impl DomainRepository for Writer {
    async fn replace_domains(&self, bindings: Vec<DomainBinding>) -> Result<()> {
        let guard = self.parent_guard.as_ref().ok_or_else(|| {
            flare_admin_kernel::fault::Fault::new(
                flare_admin_kernel::fault::FaultKind::Unavailable,
                "error.service.unavailable",
            )
        })?;
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        // New admission for this owned TX, including an empty old/input directory.
        // Never silently SET a caller/connection's isolation or retry the workflow.
        let isolation: String =
            sqlx::query_scalar("SELECT pg_catalog.current_setting('transaction_isolation')")
                .fetch_one(&mut *tx)
                .await
                .map_err(map_error)?;
        if isolation != "read committed" {
            return Err(Error::bad(
                "login domain replacement requires READ COMMITTED",
            ));
        }
        unit_of_work::reserve(&mut tx).await?;
        // A plain source read precedes the parent set: no child row/exclusive lock.
        // Whole-directory replacement removes old tenants as well as inserting new ones.
        let previous: Vec<String> =
            sqlx::query_scalar("SELECT DISTINCT tenant_id FROM platform_iam.flare_login_domains")
                .fetch_all(&mut *tx)
                .await
                .map_err(map_error)?;
        let mut protected: BTreeSet<String> = previous.into_iter().collect();
        protected.extend(bindings.iter().map(|b| b.tenant_id.clone()));
        for tenant_id in &protected {
            guard
                .lock_existing_parent(&mut InTx::of(&mut tx), tenant_id)
                .await?;
        }
        sqlx::query("SELECT pg_advisory_xact_lock(81402902)")
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
        // RC gives a fresh source snapshot after waiting for the existing serializer.
        // Do not add a newly discovered parent while holding the owner lock: that would
        // invert parent -> owner and can deadlock a purge. Abort without any child DML.
        let current: Vec<String> =
            sqlx::query_scalar("SELECT DISTINCT tenant_id FROM platform_iam.flare_login_domains")
                .fetch_all(&mut *tx)
                .await
                .map_err(map_error)?;
        if current
            .iter()
            .any(|tenant_id| !protected.contains(tenant_id))
        {
            return Err(Error::Conflict(
                "登录域名配置引用的租户已变更，请重新提交".into(),
            ));
        }
        sqlx::query("DELETE FROM platform_iam.flare_login_domains")
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
        for b in bindings {
            sqlx::query(
                "INSERT INTO platform_iam.flare_login_domains(hostname,tenant_id) VALUES($1,$2)",
            )
            .bind(b.hostname)
            .bind(b.tenant_id)
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
        }
        flare_admin_audit::api::transaction::record_current(
            &mut InTx::of(&mut tx),
            None,
            None,
            "login_domains",
            "directory",
            "replaced",
        )
        .await?;
        unit_of_work::stage_response(&mut tx, &()).await?;
        tx.commit().await.map_err(map_error)
    }
}

#[async_trait]
impl DomainReadModel for Postgres {
    async fn domains(&self) -> Result<Vec<DomainBinding>> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT hostname,tenant_id FROM platform_iam.flare_login_domains ORDER BY hostname",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_error)?;
        Ok(rows
            .into_iter()
            .map(|(hostname, tenant_id)| DomainBinding {
                hostname,
                tenant_id,
            })
            .collect())
    }

    async fn bound_tenant(&self, host: &str) -> Result<Option<Realm>> {
        let row: Option<(String, String, bool)> = sqlx::query_as("SELECT t.id,t.code,t.is_active FROM platform_iam.flare_login_domains d JOIN platform_catalog_read.tenants t ON t.id=d.tenant_id WHERE d.hostname=$1")
            .bind(host)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_error)?;
        match row {
            Some((tenant_id, tenant_code, true)) => Ok(Some(Realm {
                tenant_id,
                tenant_code,
                dedicated: true,
            })),
            Some(_) => Err(Error::Forbidden),
            None => Ok(None),
        }
    }

    async fn tenant_by_code(&self, code: &str) -> Result<Realm> {
        let (tenant_id, tenant_code): (String, String) = sqlx::query_as(
            "SELECT id,code FROM platform_catalog_read.tenants WHERE code=$1 AND is_active",
        )
        .bind(code)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_error)?
        .ok_or(Error::Forbidden)?;
        Ok(Realm {
            tenant_id,
            tenant_code,
            dedicated: false,
        })
    }
}
