pub mod aggregate;
pub mod ports;
pub mod read_repo;
pub mod write_repo;
use flare_admin_kernel::{Error, Result, required};
/// Lowercase SHA-256 hex of a bearer secret: what refresh families and personal tokens store.
pub fn fingerprint(token: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(token.as_bytes()))
}
#[derive(Clone, Debug)]
pub struct Actor {
    pub id: String,
    pub name: String,
    pub tenant_id: Option<String>,
    pub role: String,
    /// Fresh employee state, never a trusted JWT claim or caller-supplied header.
    pub must_change_password: bool,
}
pub fn credential_change_required(attrs: &serde_json::Value) -> bool {
    // Malformed persisted flags fail closed. Absence is the normal established account.
    attrs
        .get("must_change_password")
        .is_some_and(|v| v != &serde_json::Value::Bool(false))
}
impl Actor {
    pub fn tenant(&self) -> Result<&str> {
        self.tenant_id
            .as_deref()
            .ok_or_else(|| Error::bad("error.auth.tenant"))
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Login {
    pub username: String,
    pub password: String,
    #[serde(skip)]
    pub tenant_code: Option<String>,
    pub captcha_token: Option<String>,
}
impl Login {
    pub fn validate(&self) -> Result<()> {
        required(&self.username, "用户名", 128)?;
        required(&self.password, "密码", 256)
    }
    pub fn throttle_key(&self) -> String {
        format!(
            "{}:{}",
            self.tenant_code
                .as_deref()
                .unwrap_or("")
                .trim()
                .to_lowercase(),
            self.username.trim().to_lowercase()
        )
    }
}
#[derive(serde::Deserialize)]
pub struct Profile {
    pub display_name: String,
    pub avatar: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub password: Option<String>,
    pub current_password: Option<String>,
}
impl Profile {
    pub fn validate(&self) -> Result<()> {
        required(&self.display_name, "姓名", 128)?;
        if let Some(p) = &self.password
            && !p.is_empty()
            && !(6..=256).contains(&p.len())
        {
            return Err(Error::bad("error.password.length"));
        }
        if self.password.as_deref().is_some_and(|p| !p.is_empty())
            && self.current_password.as_deref().is_none_or(str::is_empty)
        {
            return Err(Error::bad("修改密码须提供当前密码"));
        }
        if self.password.as_deref().is_some_and(|p| !p.is_empty())
            && self.password == self.current_password
        {
            return Err(flare_admin_kernel::fault::Fault::validation(
                "error.auth.passwordUnchanged",
            )
            .into());
        }
        Ok(())
    }
}
pub struct LoginPolicy {
    pub allow_platform: bool,
    pub tenant_id: Option<String>,
    pub tenant_code: Option<String>,
    pub captcha_enabled: bool,
}
impl LoginPolicy {
    pub fn scope(&self) -> &str {
        self.tenant_id.as_deref().unwrap_or("global")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn password_change_requires_current_password() {
        let profile = Profile {
            display_name: "Admin".into(),
            avatar: None,
            phone: None,
            email: None,
            password: Some("new-password-123".into()),
            current_password: None,
        };
        assert!(profile.validate().is_err());
        let profile = Profile {
            current_password: Some("existing-password".into()),
            ..profile
        };
        assert!(profile.validate().is_ok());
        let profile = Profile {
            password: profile.current_password.clone(),
            ..profile
        };
        assert!(
            profile.validate().is_err(),
            "reusing the initial password must not clear the mandatory change"
        );
    }

    #[test]
    fn required_credential_change_is_current_and_fail_closed() {
        for attrs in [
            serde_json::json!({}),
            serde_json::json!({"must_change_password": false}),
        ] {
            assert!(!credential_change_required(&attrs));
        }
        for value in [
            serde_json::json!(true),
            serde_json::json!("false"),
            serde_json::json!(null),
            serde_json::json!(0),
        ] {
            assert!(credential_change_required(
                &serde_json::json!({"must_change_password":value})
            ));
        }
    }
}
