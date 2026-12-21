//! The initializer's version marker belongs to Kernel persistence.
use sqlx::{PgConnection, Postgres, Transaction};

pub async fn digest(connection: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    let exists: bool =
        sqlx::query_scalar("SELECT to_regclass('platform_kernel.initial_schema') IS NOT NULL")
            .fetch_one(&mut *connection)
            .await?;
    if !exists {
        return Ok(None);
    }
    sqlx::query_scalar("SELECT schema_sha256 FROM platform_kernel.initial_schema WHERE version=1")
        .fetch_optional(connection)
        .await
}

pub async fn record(connection: &mut PgConnection, digest: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO platform_kernel.initial_schema(version,schema_sha256) VALUES(1,$1)")
        .bind(digest)
        .execute(connection)
        .await?;
    Ok(())
}

/// Serialize schema work with the initializer until the outer transaction ends.
/// The caller sets its lock timeout before acquiring the lock.
pub async fn lock(tx: &mut Transaction<'_, Postgres>) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(5065494824365673544)")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Advance the B-05 v1 ledger after the caller has verified the old catalog
/// under `lock` and applied the associated ACL change in this transaction.
/// A missing/mismatched row (including replay) returns RowNotFound. The caller
/// rolls back on any error and owns full-catalog verification and commit.
pub async fn advance_b05(tx: &mut Transaction<'_, Postgres>) -> Result<(), sqlx::Error> {
    lock(tx).await?;
    sqlx::query(
        "UPDATE platform_kernel.initial_schema SET schema_sha256 = $2
         WHERE version = 1 AND schema_sha256 = $1 RETURNING version",
    )
    .bind("a9669ffa5e3fa8806cd7f4306f932a2a64e31d9629ea5d35a894308f13f2b80e")
    .bind("631f736398575143730e5e21bbc244630607c24ed76070b68c04fa4b4cedac37")
    .fetch_one(&mut **tx)
    .await?;
    Ok(())
}
