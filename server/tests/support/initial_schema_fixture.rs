//! Fresh nonce-owned functional fixtures use the same schema as deployment.
use sqlx::PgPool;

pub async fn create(pool: &PgPool) -> anyhow::Result<()> {
    let name: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(pool)
        .await?;
    let nonce = [
        "flare_resources_",
        "flare_functional_",
        "flare_todos_",
        "flare_mfa_test_",
    ]
    .into_iter()
    .find_map(|prefix| name.strip_prefix(prefix));
    anyhow::ensure!(
        nonce.is_some_and(|v| v.len() == 32 && v.bytes().all(|b| b.is_ascii_hexdigit())),
        "fresh functional nonce database required"
    );
    let empty: bool = sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM pg_namespace WHERE nspname LIKE 'platform\\_%' ESCAPE '\\')")
        .fetch_one(pool).await?;
    anyhow::ensure!(empty, "refuse an existing initialized fixture");
    sqlx::raw_sql(flare_admin::bootstrap::initial::db_roles::SQL)
        .execute(pool)
        .await?;
    let host = flare_admin::bootstrap::wire::iam::host()?;
    let mut tx = pool.begin().await?;
    for sql in [
        flare_admin::bootstrap::initial::schema::sql(),
        flare_admin::bootstrap::initial::schema::seeds(),
    ] {
        sqlx::raw_sql(&sql).execute(&mut *tx).await?;
    }
    flare_admin_iam::api::permission_catalog::sync_in_transaction(&mut tx, &host.catalog).await?;
    let mut fence = flare_admin_iam::api::RoleBundleTransaction::lock(&mut tx).await?;
    flare_admin_iam::api::role_bindings::seed_new_defaults(&mut fence, &host.catalog).await?;
    tx.commit().await?;
    Ok(())
}
