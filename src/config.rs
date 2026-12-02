use std::{env, net::SocketAddr};
pub struct Config {
    pub database_url: String,
    pub jwt_secret: String,
    pub bind: SocketAddr,
    pub deployment: flare_admin_settings::domain::Deployment,
}
impl Config {
    pub fn load() -> anyhow::Result<Self> {
        dotenvy::dotenv().ok();
        let jwt_secret = env::var("JWT_SECRET")?;
        anyhow::ensure!(
            jwt_secret.len() >= 32 && !jwt_secret.contains("change-me"),
            "JWT_SECRET must be a unique secret of at least 32 bytes"
        );
        let mode = match env::var("APP_MODE")
            .unwrap_or_else(|_| "multi".into())
            .as_str()
        {
            "single" => flare_admin_settings::domain::AppMode::Single,
            "multi" => flare_admin_settings::domain::AppMode::Multi,
            _ => anyhow::bail!("APP_MODE must be single or multi"),
        };
        let entry_hosts = env::var("APP_ENTRY_HOSTS")
            .unwrap_or_else(|_| "localhost,127.0.0.1".into())
            .split(',')
            .map(|v| flare_admin_settings::domain::normalize_host(v.trim()))
            .collect::<Result<Vec<_>, _>>()?;
        anyhow::ensure!(
            !entry_hosts.is_empty(),
            "APP_ENTRY_HOSTS must contain an application host"
        );
        Ok(Self {
            deployment: flare_admin_settings::domain::Deployment {
                mode,
                entry_hosts,
                default_tenant_code: env::var("APP_DEFAULT_TENANT")
                    .unwrap_or_else(|_| "default".into()),
            },
            database_url: env::var("DATABASE_URL")?,
            jwt_secret,
            bind: env::var("BIND_ADDRESS")
                .unwrap_or_else(|_| "127.0.0.1:8088".into())
                .parse()?,
        })
    }
}
