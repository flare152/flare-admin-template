use std::{env, net::SocketAddr};
pub struct Config {
    pub database_url: String,
    pub jwt_secret: String,
    pub bind: SocketAddr,
}
impl Config {
    pub fn load() -> anyhow::Result<Self> {
        dotenvy::dotenv().ok();
        let jwt_secret = env::var("JWT_SECRET")?;
        anyhow::ensure!(
            jwt_secret.len() >= 32 && !jwt_secret.contains("change-me"),
            "JWT_SECRET must be a unique secret of at least 32 bytes"
        );
        Ok(Self {
            database_url: env::var("DATABASE_URL")?,
            jwt_secret,
            bind: env::var("BIND_ADDRESS")
                .unwrap_or_else(|_| "127.0.0.1:8088".into())
                .parse()?,
        })
    }
}
pub async fn bootstrap(pool: &sqlx::PgPool) -> anyhow::Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(81402901)")
        .execute(&mut *tx)
        .await?;
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM iam_employees WHERE tenant_id IS NULL")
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
        let hash = iam_core::crypto::hash_password(&password)?;
        sqlx::query("INSERT INTO iam_employees(id,tenant_id,username,password_hash,display_name) VALUES ('1000000000000000003',NULL,'superAdmin',$1,'平台管理员'),('1000000000000000002','1000000000000000001','admin',$1,'租户管理员')").bind(hash).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO iam_tenant_superusers(tenant_id,user_sub) VALUES ('1000000000000000001','1000000000000000002')").execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}
