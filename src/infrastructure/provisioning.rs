use std::env;
pub async fn bootstrap(pool: &sqlx::PgPool) -> anyhow::Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(81402901)")
        .execute(&mut *tx)
        .await?;
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM flare_iam_employees WHERE tenant_id IS NULL")
            .fetch_one(&mut *tx)
            .await?;
    if count == 0 {
        let password = env::var("BOOTSTRAP_PASSWORD").map_err(|_| {
            anyhow::anyhow!("First startup requires BOOTSTRAP_PASSWORD (12+ characters)")
        })?;
        anyhow::ensure!(
            password.len() >= 12,
            "BOOTSTRAP_PASSWORD must contain 12+ characters"
        );
        let hash = flare_admin_kernel::hash_password(&password)?;
        sqlx::query("INSERT INTO flare_iam_employees(id,tenant_id,username,password_hash,display_name) VALUES ('1000000000000000003',NULL,'superAdmin',$1,'平台管理员'),('1000000000000000002','1000000000000000001','admin',$1,'租户管理员')").bind(hash).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO flare_iam_tenant_superusers(tenant_id,user_sub) VALUES ('1000000000000000001','1000000000000000002')").execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}
