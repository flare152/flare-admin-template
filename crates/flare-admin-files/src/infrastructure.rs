use crate::domain::{FileAsset, FileName};
use async_trait::async_trait;
use flare_admin_kernel::{Page, Result, TenantId};
use serde_json::Value;
// Transactional PostgreSQL blob adapter; metadata queries never select file bytes.
use crate::application::*;
use flare_admin_kernel::Error;
use flare_admin_kernel::persistence::map_error;
use serde_json::json;
#[cfg(feature = "s3")]
mod s3;

#[cfg(feature = "s3")]
pub use s3::Cleanup;

#[derive(Clone, Default)]
pub enum BytesStore {
    #[default]
    Postgres,
    #[cfg(feature = "s3")]
    S3(flare_admin_storage_s3::api::S3Store),
}

#[derive(Clone)]
pub struct Postgres {
    pool: sqlx::PgPool,
    bytes: BytesStore,
}

impl Postgres {
    pub fn new(pool: sqlx::PgPool, bytes: BytesStore) -> Self {
        Self { pool, bytes }
    }
}

async fn insert_metadata(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant: &TenantId,
    actor: &str,
    file: &FileAsset,
    size: usize,
) -> Result<String> {
    sqlx::query_scalar("INSERT INTO platform_files.flare_files(tenant_id,name,size_bytes,sha256,created_by) VALUES($1,$2,$3,$4,$5) RETURNING id")
        .bind(tenant.as_str())
        .bind(file.name.as_str())
        .bind(i64::try_from(size).map_err(|_| Error::Unavailable)?)
        .bind(file.checksum_hex())
        .bind(actor)
        .fetch_one(&mut **tx)
        .await
        .map_err(map_error)
}

#[async_trait]
impl FileRepository for Postgres {
    async fn insert(&self, t: &TenantId, actor: &str, file: FileAsset) -> Result<String> {
        match &self.bytes {
            #[cfg(feature = "s3")]
            BytesStore::S3(store) => s3::insert(&self.pool, store, t, actor, file).await,
            BytesStore::Postgres => {
                let mut tx = self.pool.begin().await.map_err(map_error)?;
                let id = insert_metadata(&mut tx, t, actor, &file, file.bytes.len()).await?;
                sqlx::query("INSERT INTO platform_files.flare_file_contents(tenant_id,file_id,content) VALUES($1,$2,$3)")
                    .bind(t.as_str()).bind(&id).bind(file.bytes)
                    .execute(&mut *tx).await.map_err(map_error)?;
                tx.commit().await.map_err(map_error)?;
                Ok(id)
            }
        }
    }
    async fn rename(&self, t: &TenantId, id: &str, name: FileName) -> Result<()> {
        let n = sqlx::query(
            "UPDATE platform_files.flare_files SET name=$3,updated_at=ms_now() WHERE tenant_id=$1 AND id=$2",
        )
        .bind(t.as_str())
        .bind(id)
        .bind(name.as_str())
        .execute(&self.pool)
        .await
        .map_err(map_error)?
        .rows_affected();
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }
    async fn delete(&self, t: &TenantId, id: &str) -> Result<()> {
        match &self.bytes {
            #[cfg(feature = "s3")]
            BytesStore::S3(_) => return s3::delete(&self.pool, t, id).await,
            BytesStore::Postgres => {}
        }
        let n = sqlx::query("DELETE FROM platform_files.flare_files WHERE tenant_id=$1 AND id=$2")
            .bind(t.as_str())
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_error)?
            .rows_affected();
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }
}
#[async_trait]
impl FileReadModel for Postgres {
    async fn list(&self, t: &TenantId, p: Page) -> Result<Value> {
        let (page, size) = p.bounds();
        let q = format!("%{}%", p.keyword.unwrap_or_default());
        let total: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM platform_files.flare_files WHERE tenant_id=$1 AND name ILIKE $2",
        )
        .bind(t.as_str())
        .bind(&q)
        .fetch_one(&self.pool)
        .await
        .map_err(map_error)?;
        let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(f) FROM platform_files.flare_files f WHERE tenant_id=$1 AND name ILIKE $2 ORDER BY created_at DESC,id DESC LIMIT $3 OFFSET $4")
            .bind(t.as_str())
            .bind(q)
            .bind(size)
            .bind((page-1)*size)
            .fetch_all(&self.pool)
            .await
            .map_err(map_error)?;
        Ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
    }
    async fn detail(&self, t: &TenantId, id: &str) -> Result<Value> {
        sqlx::query_scalar(
            "SELECT to_jsonb(f) FROM platform_files.flare_files f WHERE tenant_id=$1 AND id=$2",
        )
        .bind(t.as_str())
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_error)?
        .ok_or(Error::NotFound)
    }
    async fn download(&self, t: &TenantId, id: &str) -> Result<Download> {
        match &self.bytes {
            #[cfg(feature = "s3")]
            BytesStore::S3(store) => return s3::download(&self.pool, store, t, id).await,
            BytesStore::Postgres => {}
        }
        let row:Option<(String,Vec<u8>)>=sqlx::query_as("SELECT f.name,c.content FROM platform_files.flare_files f JOIN platform_files.flare_file_contents c ON c.tenant_id=f.tenant_id AND c.file_id=f.id WHERE f.tenant_id=$1 AND f.id=$2")
            .bind(t.as_str())
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_error)?;
        let (name, bytes) = row.ok_or(Error::NotFound)?;
        Ok(Download { name, bytes })
    }
}
