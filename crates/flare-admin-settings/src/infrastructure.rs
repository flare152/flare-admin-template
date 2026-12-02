use crate::{application::*, domain::*};
use async_trait::async_trait;
use flare_admin_kernel::infrastructure::map_error;
use flare_admin_kernel::{Error, Result};
#[derive(Clone)]
pub struct Postgres {
    pub pool: sqlx::PgPool,
}
#[async_trait]
impl SettingsRepository for Postgres {
    async fn save(&self, s: Settings) -> Result<()> {
        let key = s.scope.as_deref().unwrap_or("global");
        let data = serde_json::to_value(s.values).map_err(|_| Error::Unavailable)?;
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        if let Some(t) = &s.scope {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM flare_iam_tenants WHERE id=$1)")
                    .bind(t)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(map_error)?;
            if !exists {
                return Err(Error::NotFound);
            }
        }
        let row:Option<i64>=sqlx::query_scalar("INSERT INTO flare_settings(scope,tenant_id,values,revision) SELECT $1,$2,$3,1 WHERE $4=0 ON CONFLICT(scope) DO NOTHING RETURNING revision").bind(key).bind(&s.scope).bind(&data).bind(s.revision).fetch_optional(&mut *tx).await.map_err(map_error)?;
        if row.is_none() {
            let n=sqlx::query("UPDATE flare_settings SET values=$2,revision=revision+1,updated_at=ms_now() WHERE scope=$1 AND revision=$3").bind(key).bind(data).bind(s.revision).execute(&mut *tx).await.map_err(map_error)?.rows_affected();
            if n == 0 {
                return Err(Error::Conflict("配置已变更，请刷新后重试".into()));
            }
        }
        tx.commit().await.map_err(map_error)
    }
    async fn replace_domains(&self, bindings: Vec<DomainBinding>) -> Result<()> {
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        sqlx::query("SELECT pg_advisory_xact_lock(81402902)")
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
        sqlx::query("DELETE FROM flare_login_domains")
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
        for b in bindings {
            sqlx::query("INSERT INTO flare_login_domains(hostname,tenant_id) VALUES($1,$2)")
                .bind(b.hostname)
                .bind(b.tenant_id)
                .execute(&mut *tx)
                .await
                .map_err(map_error)?;
        }
        tx.commit().await.map_err(map_error)
    }
}
#[async_trait]
impl SettingsReadModel for Postgres {
    async fn get(&self, scope: Option<&str>) -> Result<(Overrides, i64)> {
        let row: Option<(serde_json::Value, i64)> =
            sqlx::query_as("SELECT values,revision FROM flare_settings WHERE scope=$1")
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
    async fn domains(&self) -> Result<Vec<DomainBinding>> {
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT hostname,tenant_id FROM flare_login_domains ORDER BY hostname")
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
        let row:Option<(String,String,bool)>=sqlx::query_as("SELECT t.id,t.code,t.is_active FROM flare_login_domains d JOIN flare_iam_tenants t ON t.id=d.tenant_id WHERE d.hostname=$1").bind(host).fetch_optional(&self.pool).await.map_err(map_error)?;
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
        let (tenant_id, tenant_code): (String, String) =
            sqlx::query_as("SELECT id,code FROM flare_iam_tenants WHERE code=$1 AND is_active")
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
