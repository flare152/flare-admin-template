use flare_admin_kernel::api::scheduler::{
    application::TaskHandler,
    domain::{Claim, JobScope},
};
use flare_admin_storage_s3::api::{
    ByteStream, Error as S3Error, ObjectKey, ObjectVersion, S3Store,
};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use super::{Download, Error, FileAsset, Result, TenantId, insert_metadata, map_error};

pub(super) async fn insert(
    pool: &PgPool,
    store: &S3Store,
    tenant: &TenantId,
    actor: &str,
    mut file: FileAsset,
) -> Result<String> {
    let key = ObjectKey::new(format!("files/{}", Uuid::new_v4())).map_err(unavailable)?;
    sqlx::query(
        "INSERT INTO platform_files.s3_objects(object_key,tenant_id,cleanup_after_ms)
         VALUES($1,$2,public.ms_now()+1800000)",
    )
    .bind(key.as_str())
    .bind(tenant.as_str())
    .execute(pool)
    .await
    .map_err(map_error)?;

    // The reservation survives a timeout or unconfirmed commit; a worker cleans it if
    // the file never becomes visible. No database transaction spans object transfer.
    let size = file.bytes.len();
    let length = u64::try_from(size).map_err(|_| Error::Unavailable)?;
    let bytes = std::mem::take(&mut file.bytes);
    let object = store
        .put_if_absent(&key, length, &file.sha256, ByteStream::from(bytes))
        .await
        .map_err(unavailable)?;
    let version = object
        .version
        .filter(|version| version.as_str() != "null")
        .ok_or(Error::Unavailable)?;
    let mut tx = pool.begin().await.map_err(map_error)?;
    let id = insert_metadata(&mut tx, tenant, actor, &file, size).await?;
    let changed = sqlx::query(
        "UPDATE platform_files.s3_objects
         SET file_id=$3,object_version=$4
         WHERE object_key=$1 AND tenant_id=$2 AND file_id IS NULL
           AND NOT cleanup_claimed AND cleanup_after_ms > public.ms_now()",
    )
    .bind(key.as_str())
    .bind(tenant.as_str())
    .bind(&id)
    .bind(version.as_str())
    .execute(&mut *tx)
    .await
    .map_err(map_error)?;
    if changed.rows_affected() != 1 {
        return Err(Error::Unavailable);
    }
    tx.commit().await.map_err(map_error)?;
    Ok(id)
}

pub(super) async fn download(
    pool: &PgPool,
    store: &S3Store,
    tenant: &TenantId,
    id: &str,
) -> Result<Download> {
    let row: Option<(String, String, i64, String, Option<String>)> = sqlx::query_as(
        "SELECT f.name,f.sha256,f.size_bytes,s.object_key,s.object_version
         FROM platform_files.flare_files f
         JOIN platform_files.s3_objects s ON s.tenant_id=f.tenant_id AND s.file_id=f.id
         WHERE f.tenant_id=$1 AND f.id=$2",
    )
    .bind(tenant.as_str())
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(map_error)?;
    let (name, checksum, size, key, version) = row.ok_or(Error::NotFound)?;
    let size = u64::try_from(size).map_err(|_| Error::Unavailable)?;
    let key = ObjectKey::new(key).map_err(unavailable)?;
    let version = version
        .map(ObjectVersion::new)
        .transpose()
        .map_err(unavailable)?;
    let mut bytes = Vec::new();
    store
        .get(&key, version.as_ref(), None, size)
        .await
        .map_err(unavailable)?
        .write_to(&mut bytes)
        .await
        .map_err(unavailable)?;
    if format!("{:x}", Sha256::digest(&bytes)) != checksum {
        return Err(Error::Unavailable);
    }
    Ok(Download { name, bytes })
}

pub(super) async fn delete(pool: &PgPool, tenant: &TenantId, id: &str) -> Result<()> {
    let mut tx = pool.begin().await.map_err(map_error)?;
    let detached = sqlx::query(
        "UPDATE platform_files.s3_objects SET file_id=NULL,cleanup_after_ms=public.ms_now()
         WHERE tenant_id=$1 AND file_id=$2",
    )
    .bind(tenant.as_str())
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(map_error)?;
    if detached.rows_affected() != 1 {
        return Err(Error::NotFound);
    }
    sqlx::query("DELETE FROM platform_files.flare_files WHERE tenant_id=$1 AND id=$2")
        .bind(tenant.as_str())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(map_error)?;
    tx.commit().await.map_err(map_error)
}

pub struct Cleanup {
    pub pool: PgPool,
    pub store: S3Store,
}

#[async_trait::async_trait]
impl TaskHandler for Cleanup {
    fn code(&self) -> &'static str {
        "files.s3_cleanup"
    }
    fn label(&self) -> &'static str {
        "对象清理"
    }
    fn scope(&self) -> JobScope {
        JobScope::Platform
    }

    async fn execute(&self, _: &Claim) -> Result<serde_json::Value> {
        let mut cleaned = 0;
        for _ in 0..10 {
            let row: Option<(String, Option<String>, i64)> = sqlx::query_as(
                "WITH candidate AS (
                    SELECT object_key FROM platform_files.s3_objects
                    WHERE file_id IS NULL AND cleanup_after_ms <= public.ms_now()
                    ORDER BY cleanup_after_ms,object_key FOR UPDATE SKIP LOCKED LIMIT 1
                 )
                 UPDATE platform_files.s3_objects AS row
                 SET cleanup_after_ms=public.ms_now()+1800000,cleanup_claimed=true
                 FROM candidate WHERE row.object_key=candidate.object_key
                 RETURNING row.object_key,row.object_version,row.cleanup_after_ms",
            )
            .fetch_optional(&self.pool)
            .await
            .map_err(map_error)?;
            let Some((key, version, lease)) = row else {
                break;
            };
            let key = ObjectKey::new(key).map_err(unavailable)?;
            let version = version
                .map(ObjectVersion::new)
                .transpose()
                .map_err(unavailable)?;
            remove(&self.store, &key, version)
                .await
                .map_err(unavailable)?;
            let removed = sqlx::query(
                "DELETE FROM platform_files.s3_objects
                 WHERE object_key=$1 AND file_id IS NULL AND cleanup_after_ms=$2",
            )
            .bind(key.as_str())
            .bind(lease)
            .execute(&self.pool)
            .await
            .map_err(map_error)?;
            cleaned += removed.rows_affected();
        }
        Ok(serde_json::json!({ "cleaned": cleaned }))
    }
}

async fn remove(
    store: &S3Store,
    key: &ObjectKey,
    version: Option<ObjectVersion>,
) -> std::result::Result<(), S3Error> {
    let version = match version {
        Some(version) => Some(version),
        None => match store.head(key, None).await {
            Ok(stat) => stat.version,
            Err(S3Error::NotFound) => return Ok(()),
            Err(error) => return Err(error),
        },
    };
    match store.delete(key, version.as_ref()).await {
        Ok(()) | Err(S3Error::NotFound) => Ok(()),
        Err(error) => Err(error),
    }
}

fn unavailable(_: S3Error) -> Error {
    Error::Unavailable
}
