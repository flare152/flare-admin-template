//! IAM-owned code directory synchronization; no implicit role or employee grants.
//! The catalog itself comes from the host (`IamHost::catalog`).
use crate::domain::aggregate::rbac::permission_catalog::PermissionCatalog;
use sqlx::{Connection, PgConnection, Postgres, Transaction, pool::PoolConnection};

async fn matches(
    connection: &mut PgConnection,
    catalog: &PermissionCatalog,
) -> anyhow::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM platform_iam.catalog_state
         WHERE singleton AND catalog_sha256=$1)
         AND NOT EXISTS(SELECT 1 FROM unnest($2::text[]) expected(code)
          WHERE NOT EXISTS(SELECT 1 FROM platform_iam.flare_iam_permissions p WHERE p.code=expected.code))",
    )
    .bind(catalog.digest()).bind(catalog.codes()).fetch_one(connection).await
    .map_err(|_| anyhow::anyhow!("admin permission directory state unavailable"))
}

/// External runtimes only SELECT; a stale/missing catalog requires the migrator.
pub async fn validate(
    connection: &mut PgConnection,
    catalog: &PermissionCatalog,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        matches(connection, catalog).await?,
        "admin permission directory differs; run the one-shot migrator"
    );
    Ok(())
}

/// Consumes the migrator's SAME connection after SQLx DDL. Data and hash commit together.
/// Existing names/menu metadata and permissions referenced by bindings are never removed.
/// A matching replay does not allocate IDs, change timestamps or rewrite the state row.
/// The owned connection is retired on completion/error/cancellation. A cancelled SQLx
/// query can leave unread protocol responses, so it must not be returned for reuse.
pub async fn sync(
    mut connection: PoolConnection<Postgres>,
    catalog: &PermissionCatalog,
) -> anyhow::Result<()> {
    connection.close_on_drop();
    if matches(&mut connection, catalog).await? {
        return Ok(());
    }
    let mut tx = connection.begin().await?;
    sync_in_transaction(&mut tx, catalog).await?;
    tx.commit()
        .await
        .map_err(|_| anyhow::anyhow!("permission directory commit unconfirmed"))
}

/// Initial schema and its code-owned directory commit together. Does not create
/// a user, bind roles, commit the caller's transaction or repair old prototypes.
pub async fn sync_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    catalog: &PermissionCatalog,
) -> anyhow::Result<()> {
    // This is our owned transaction, not a borrowed application UOW. Keep stricter
    // inherited limits while avoiding an unbounded advisory/table lock wait.
    sqlx::query(
        "SELECT set_config('lock_timeout',LEAST(COALESCE(NULLIF((SELECT setting::bigint
          FROM pg_catalog.pg_settings WHERE name='lock_timeout'),0),2000),2000)::text,true),
         set_config('statement_timeout',LEAST(COALESCE(NULLIF((SELECT setting::bigint
          FROM pg_catalog.pg_settings WHERE name='statement_timeout'),0),5000),5000)::text,true)",
    )
    .execute(&mut **tx)
    .await
    .map_err(|_| anyhow::anyhow!("permission directory budget unavailable"))?;
    sqlx::query("SELECT pg_advisory_xact_lock(5065494824365673543)")
        .execute(&mut **tx)
        .await
        .map_err(|_| anyhow::anyhow!("permission directory synchronization unavailable"))?;
    // Serialize directory writers before the absent-code checks; retain existing metadata.
    sqlx::query("LOCK TABLE platform_iam.flare_iam_permissions IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut **tx)
        .await
        .map_err(|_| anyhow::anyhow!("permission directory synchronization unavailable"))?;
    if !matches(tx, catalog).await? {
        sqlx::query(
            "INSERT INTO platform_iam.flare_iam_permissions(code,name,resource_type,visible)
             SELECT expected.code,expected.code,'api',false FROM unnest($1::text[]) expected(code)
             WHERE NOT EXISTS(SELECT 1 FROM platform_iam.flare_iam_permissions p WHERE p.code=expected.code)
             ORDER BY expected.code COLLATE \"C\"",
        ).bind(catalog.codes()).execute(&mut **tx).await
            .map_err(|_| anyhow::anyhow!("permission directory synchronization unavailable"))?;
        sqlx::query(
            "INSERT INTO platform_iam.catalog_state(singleton,catalog_sha256) VALUES(true,$1)
             ON CONFLICT(singleton) DO UPDATE SET catalog_sha256=EXCLUDED.catalog_sha256,synced_at=public.ms_now()
             WHERE platform_iam.catalog_state.catalog_sha256 IS DISTINCT FROM EXCLUDED.catalog_sha256",
        ).bind(catalog.digest()).execute(&mut **tx).await
            .map_err(|_| anyhow::anyhow!("permission directory synchronization unavailable"))?;
        validate(tx, catalog).await?;
    }
    Ok(())
}
