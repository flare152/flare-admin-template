use crate::{application::*, domain::Asset};
use async_trait::async_trait;
use flare_admin_kernel::persistence::map_error;
use flare_admin_kernel::{Error, Page, Result, TenantId};
use sqlx::{PgPool, Row, postgres::PgRow};
#[derive(Clone)]
pub struct Postgres {
    pub pool: PgPool,
}
fn record(row: PgRow) -> queries::Record {
    queries::Record {
        id: row.get("id"),
        code: row.get("code"),
        name: row.get("name"),
        location: row.get("location"),
        custodian: row.get("custodian"),
        description: row.get("description"),
        quantity: row.get("quantity"),
        is_active: row.get("is_active"),
        revision: row.get("revision"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}
impl Postgres {
    async fn check_write(&self, tenant: &TenantId, id: &str, changed: u64) -> Result<()> {
        if changed > 0 {
            return Ok(());
        }
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM platform_asset.flare_assets WHERE tenant_id=$1 AND id=$2)",
        )
        .bind(tenant.as_str())
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .map_err(map_error)?;
        if exists {
            Err(Error::Conflict("记录已变更，请重新加载后编辑".into()))
        } else {
            Err(Error::NotFound)
        }
    }
}
#[async_trait]
impl AssetRepository for Postgres {
    async fn create(&self, tenant: &TenantId, entity: Asset) -> Result<String> {
        let input = entity.data();
        sqlx::query_scalar("INSERT INTO platform_asset.flare_assets(tenant_id,code,name,\"location\",\"custodian\",\"description\",\"quantity\",\"is_active\") VALUES($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id")
            .bind(tenant.as_str()).bind(&input.code).bind(&input.name).bind(&input.location).bind(&input.custodian).bind(&input.description).bind(input.quantity).bind(input.is_active)
            .fetch_one(&self.pool).await.map_err(map_error)
    }
    async fn update(
        &self,
        tenant: &TenantId,
        id: &str,
        revision: i64,
        entity: Asset,
    ) -> Result<()> {
        let input = entity.data();
        let changed=sqlx::query("UPDATE platform_asset.flare_assets SET code=$4,name=$5,\"location\"=$6,\"custodian\"=$7,\"description\"=$8,\"quantity\"=$9,\"is_active\"=$10,revision=revision+1,updated_at=ms_now() WHERE tenant_id=$1 AND id=$2 AND revision=$3")
            .bind(tenant.as_str()).bind(id).bind(revision).bind(&input.code).bind(&input.name).bind(&input.location).bind(&input.custodian).bind(&input.description).bind(input.quantity).bind(input.is_active)
            .execute(&self.pool).await.map_err(map_error)?.rows_affected();
        self.check_write(tenant, id, changed).await
    }
    async fn delete(&self, tenant: &TenantId, id: &str, revision: i64) -> Result<()> {
        let changed = sqlx::query(
            "DELETE FROM platform_asset.flare_assets WHERE tenant_id=$1 AND id=$2 AND revision=$3",
        )
        .bind(tenant.as_str())
        .bind(id)
        .bind(revision)
        .execute(&self.pool)
        .await
        .map_err(map_error)?
        .rows_affected();
        self.check_write(tenant, id, changed).await
    }
}
#[async_trait]
impl AssetReadModel for Postgres {
    async fn list(&self, tenant: &TenantId, page: Page) -> Result<queries::RecordPage> {
        let (number, size) = page.bounds();
        let keyword = page.keyword.unwrap_or_default();
        let total:i64=sqlx::query_scalar("SELECT count(*) FROM platform_asset.flare_assets WHERE tenant_id=$1 AND (strpos(lower(code),lower($2))>0 OR strpos(lower(name),lower($2))>0)")
            .bind(tenant.as_str()).bind(&keyword).fetch_one(&self.pool).await.map_err(map_error)?;
        let rows=sqlx::query("SELECT id,code,name,\"location\",\"custodian\",\"description\",\"quantity\",\"is_active\",revision,created_at,updated_at FROM platform_asset.flare_assets WHERE tenant_id=$1 AND (strpos(lower(code),lower($2))>0 OR strpos(lower(name),lower($2))>0) ORDER BY created_at DESC,id DESC LIMIT $3 OFFSET $4")
            .bind(tenant.as_str()).bind(keyword).bind(size).bind((number-1)*size).fetch_all(&self.pool).await.map_err(map_error)?;
        Ok(queries::RecordPage {
            items: rows.into_iter().map(record).collect(),
            total,
            page: number,
            page_size: size,
        })
    }
    async fn detail(&self, tenant: &TenantId, id: &str) -> Result<queries::Record> {
        sqlx::query("SELECT id,code,name,\"location\",\"custodian\",\"description\",\"quantity\",\"is_active\",revision,created_at,updated_at FROM platform_asset.flare_assets WHERE tenant_id=$1 AND id=$2")
            .bind(tenant.as_str()).bind(id).fetch_optional(&self.pool).await.map_err(map_error)?.map(record).ok_or(Error::NotFound)
    }
}
