use crate::domain::{read_repo::*, write_repo::*, *};
use async_trait::async_trait;
use flare_admin_kernel::persistence::map_error;
use flare_admin_kernel::{Error, InTx, Result};
use std::sync::Arc;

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
/// The read-only Postgres adapter intentionally has no SettingsRepository implementation.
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
impl SettingsRepository for Writer {
    async fn save(&self, s: Settings) -> Result<()> {
        let guard = self.parent_guard.as_ref().ok_or_else(|| {
            flare_admin_kernel::fault::Fault::new(
                flare_admin_kernel::fault::FaultKind::Unavailable,
                "error.service.unavailable",
            )
        })?;
        let key = s.scope.as_deref().unwrap_or("global");
        let data = serde_json::to_value(s.values).map_err(|_| Error::Unavailable)?;
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        if let Some(t) = &s.scope {
            guard
                .lock_existing_parent(&mut InTx::of(&mut tx), t)
                .await?;
        }
        let row: Option<i64> = sqlx::query_scalar("INSERT INTO platform_kernel.flare_settings(scope,tenant_id,values,revision) SELECT $1,$2,$3,1 WHERE $4=0 ON CONFLICT(scope) DO NOTHING RETURNING revision")
            .bind(key)
            .bind(&s.scope)
            .bind(&data)
            .bind(s.revision)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_error)?;
        if row.is_none() {
            let n = sqlx::query("UPDATE platform_kernel.flare_settings SET values=$2,revision=revision+1,updated_at=ms_now() WHERE scope=$1 AND revision=$3")
                .bind(key)
                .bind(data)
                .bind(s.revision)
                .execute(&mut *tx)
                .await
                .map_err(map_error)?
                .rows_affected();
            if n == 0 {
                return Err(Error::Conflict("error.settings.conflict".into()));
            }
        }
        tx.commit().await.map_err(map_error)
    }
}

#[async_trait]
impl SettingsReadModel for Postgres {
    async fn get(&self, scope: Option<&str>) -> Result<(Overrides, i64)> {
        let row: Option<(serde_json::Value, i64)> = sqlx::query_as(
            "SELECT values,revision FROM platform_kernel.flare_settings WHERE scope=$1",
        )
        .bind(scope.unwrap_or("global"))
        .fetch_optional(&self.pool)
        .await
        .map_err(map_error)?;
        match row {
            Some((v, r)) => Ok((
                serde_json::from_value(v).map_err(|_| Error::Unavailable)?,
                r,
            )),
            None => Ok((Overrides::default(), 0)),
        }
    }
}
