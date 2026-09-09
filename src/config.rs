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
