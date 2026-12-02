//! The initializer's version marker belongs to Kernel persistence.
use sqlx::PgConnection;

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
