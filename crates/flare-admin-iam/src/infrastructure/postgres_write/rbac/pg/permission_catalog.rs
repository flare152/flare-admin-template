//! IAM-owned code directory and built-in role synchronization. Built-in roles receive only their
//! catalog defaults; employees receive nothing. The catalog itself comes from the host
//! (`IamHost::catalog`).
use crate::domain::aggregate::rbac::permission_catalog::PermissionCatalog;
use crate::infrastructure::postgres_write::role_bundle::RoleBundleTransaction;
use sqlx::{Connection, PgConnection, Postgres, Transaction, pool::PoolConnection};

/// Scalar SELECT for reading this marker alongside other checks in one statement.
pub const DIGEST_SELECT: &str =
    "SELECT catalog_sha256 FROM platform_iam.catalog_state WHERE singleton";

/// The catalog's built-in roles as `key scope_type`, byte-ordered like the SQL below.
fn declared_builtin_roles(catalog: &PermissionCatalog) -> Vec<String> {
    let mut rows: Vec<String> = catalog
        .builtin_roles()
        .rules()
        .map(|rule| format!("{} {}", rule.key, rule.scope_type.as_str()))
        .collect();
    rows.sort();
    rows
}

/// Whether `platform_iam.builtin_roles` holds exactly the catalog's built-in roles.
pub(crate) async fn builtin_roles_match(
    connection: &mut PgConnection,
    catalog: &PermissionCatalog,
) -> anyhow::Result<bool> {
    sqlx::query_scalar(
        "SELECT COALESCE((SELECT array_agg(key::text||' '||scope_type ORDER BY key COLLATE \"C\")
           FROM platform_iam.builtin_roles),'{}')=$1::text[]",
    )
    .bind(declared_builtin_roles(catalog))
    .fetch_one(connection)
    .await
    .map_err(|_| anyhow::anyhow!("built-in role directory unavailable"))
}

async fn matches(
    connection: &mut PgConnection,
    catalog: &PermissionCatalog,
) -> anyhow::Result<bool> {
    if !builtin_roles_match(connection, catalog).await? {
        return Ok(false);
    }
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM platform_iam.catalog_state
         WHERE singleton AND catalog_sha256=$1)
         AND NOT EXISTS(SELECT 1 FROM unnest($2::text[]) expected(code)
          WHERE NOT EXISTS(SELECT 1 FROM platform_iam.flare_iam_permissions p WHERE p.code=expected.code))",
    )
    .bind(catalog.digest()).bind(catalog.codes()).fetch_one(connection).await
    .map_err(|_| anyhow::anyhow!("admin permission directory state unavailable"))
}

/// External runtimes only SELECT; a stale/missing catalog, or built-in roles that differ from
/// it, require the migrator.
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
/// Built-in roles follow the catalog exactly; one the catalog dropped while roles still use it,
/// or whose scope changed under them, fails the synchronization (foreign key) instead.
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
/// On a platform whose built-in roles were already seeded, an upgrade's catalog also reaches
/// them here (`role_bindings::extend_platform_defaults`): new platform built-in roles are
/// created and existing ones gain the codes this synchronization adds.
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
    // Built-in role grants are IAM writes: take the RoleBundle fence first, as every IAM writer
    // does, and only then the directory locks.
    let mut fence = RoleBundleTransaction::lock(tx)
        .await
        .map_err(|_| anyhow::anyhow!("permission directory synchronization unavailable"))?;
    let tx = fence.transaction();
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
        let added: Vec<String> = sqlx::query_scalar(
            "INSERT INTO platform_iam.flare_iam_permissions(code,name,resource_type,visible)
             SELECT expected.code,expected.code,'api',false FROM unnest($1::text[]) expected(code)
             WHERE NOT EXISTS(SELECT 1 FROM platform_iam.flare_iam_permissions p WHERE p.code=expected.code)
             ORDER BY expected.code COLLATE \"C\" RETURNING code",
        ).bind(catalog.codes()).fetch_all(&mut **tx).await
            .map_err(|_| anyhow::anyhow!("permission directory synchronization unavailable"))?;
        // Runtime logins may only read built-in roles: write them only when they differ.
        if !builtin_roles_match(tx, catalog).await? {
            let (keys, scopes): (Vec<&str>, Vec<&str>) = catalog
                .builtin_roles()
                .rules()
                .map(|rule| (rule.key.as_str(), rule.scope_type.as_str()))
                .unzip();
            sqlx::query("DELETE FROM platform_iam.builtin_roles WHERE NOT key=ANY($1::text[])")
                .bind(&keys)
                .execute(&mut **tx)
                .await
                .map_err(|_| {
                    anyhow::anyhow!("a built-in role removed from the catalog is still in use")
                })?;
            sqlx::query(
                "INSERT INTO platform_iam.builtin_roles(key,scope_type)
                 SELECT * FROM unnest($1::text[],$2::text[])
                 ON CONFLICT(key) DO UPDATE SET scope_type=EXCLUDED.scope_type
                 WHERE platform_iam.builtin_roles.scope_type<>EXCLUDED.scope_type",
            )
            .bind(&keys)
            .bind(&scopes)
            .execute(&mut **tx)
            .await
            .map_err(|_| {
                anyhow::anyhow!("a built-in role's scope changed while roles still use it")
            })?;
        }
        super::role_bindings::extend_platform_defaults(&mut fence, catalog, &added)
            .await
            .map_err(|error| anyhow::anyhow!("built-in platform roles: {error}"))?;
        let tx = fence.transaction();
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
