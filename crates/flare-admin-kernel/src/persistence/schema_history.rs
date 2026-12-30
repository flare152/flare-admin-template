//! Access to the schema migration ledger on the caller's connection.
use sqlx::PgConnection;

pub async fn exists(connection: &mut PgConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT to_regclass('platform_kernel.schema_history') IS NOT NULL")
        .fetch_one(connection)
        .await
}

/// Checks the complete ledger ID set on the caller's connection. The database's existing
/// SELECT grants determine which roles may call this operation.
pub async fn has_exact_ids(
    connection: &mut PgConnection,
    expected: &[&str],
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) = cardinality($1::text[])
         AND count(*) FILTER (WHERE migration_id = ANY($1)) = count(*)
         FROM platform_kernel.schema_history",
    )
    .bind(expected)
    .fetch_one(connection)
    .await
}

pub async fn record(
    connection: &mut PgConnection,
    id: &str,
    checksum: &str,
    from: &str,
    target: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO platform_kernel.schema_history(migration_id,migration_sha256,from_fingerprint,to_fingerprint) VALUES($1,$2,$3,$4)")
        .bind(id)
        .bind(checksum)
        .bind(from)
        .bind(target)
        .execute(connection)
        .await?;
    Ok(())
}

/// Returns the checksum, source fingerprint, target fingerprint and database match.
pub async fn read(
    connection: &mut PgConnection,
    id: &str,
) -> Result<Option<(String, String, String, bool)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT migration_sha256,from_fingerprint,to_fingerprint,database_name=current_database()
         FROM platform_kernel.schema_history WHERE migration_id=$1",
    )
    .bind(id)
    .fetch_optional(connection)
    .await
}
