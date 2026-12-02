//! Explicit fresh-platform initialization; serve never seeds legacy accounts.
pub use flare_admin_iam::api::Mode;
use flare_admin_iam::api::{initialization, initialization::InitializedAdministrator};
pub struct BootstrapReport {
    administrator: InitializedAdministrator,
    initial_password: Option<String>,
}
impl BootstrapReport {
    fn created(administrator: InitializedAdministrator, password: String, generated: bool) -> Self {
        Self {
            initial_password: (generated && administrator.created).then_some(password),
            administrator,
        }
    }
    pub fn to_json(&self) -> serde_json::Value {
        let mut report = serde_json::json!({"created":self.administrator.created,"administrator":self.administrator,"application_created":false});
        if let Some(password) = &self.initial_password {
            report["initial_password"] = password.clone().into();
        }
        report
    }
}

pub async fn bootstrap(pool: &sqlx::PgPool) -> anyhow::Result<BootstrapReport> {
    Ok(BootstrapReport {
        administrator: initialization::require_initialized(pool).await?,
        initial_password: None,
    })
}

pub async fn provision(pool: &sqlx::PgPool, mode: Mode) -> anyhow::Result<BootstrapReport> {
    if mode == Mode::Serve {
        return bootstrap(pool).await;
    }
    let username = std::env::var("BOOTSTRAP_USERNAME").unwrap_or_else(|_| "platform_admin".into());
    let (password, generated) = match std::env::var("BOOTSTRAP_PASSWORD") {
        Ok(p) => (p, false),
        Err(std::env::VarError::NotPresent) => (flare_admin_iam::api::random_password(), true),
        Err(_) => anyhow::bail!("bootstrap password encoding is invalid"),
    };
    let (kid, key) = crate::bootstrap::config::signing_key(
        std::env::var("FLARE_IAM_SIGNING_KEY").ok().as_deref(),
        std::env::var("FLARE_IAM_KEY_ID").ok().as_deref(),
    )?
    .ok_or_else(|| anyhow::anyhow!("FLARE_IAM_SIGNING_KEY is required for explicit bootstrap"))?;
    let public_jwks = match std::env::var("FLARE_IAM_PUBLIC_KEYS_JWKS") {
        Ok(value) => Some(value),
        Err(std::env::VarError::NotPresent) => None,
        Err(_) => anyhow::bail!("invalid FLARE_IAM_PUBLIC_KEYS_JWKS"),
    };
    let keys = crate::interface::http::iam::session::StaffKeys::from_keyset(
        &kid,
        &key,
        public_jwks.as_deref(),
    )?;
    let administrator = initialization::initialize(
        pool,
        &username,
        &password,
        &keys.projection_keys,
        &flare_admin_iam::api::RoleChangeOutbox,
    )
    .await?;
    Ok(BootstrapReport::created(administrator, password, generated))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_is_returned_only_for_a_new_generated_administrator() {
        for created in [false, true] {
            for generated in [false, true] {
                let report = BootstrapReport::created(
                    InitializedAdministrator {
                        admin_id: "fixture-owner".into(),
                        username: "platform_admin".into(),
                        created,
                        must_change_password: true,
                    },
                    "fixture-generated-password".into(),
                    generated,
                )
                .to_json();
                assert_eq!(
                    report.get("initial_password").is_some(),
                    created && generated
                );
                assert_eq!(report["created"], created);
                assert_eq!(report["application_created"], false);
                assert!(report.get("requested_application_id").is_none());
            }
        }
    }
}
