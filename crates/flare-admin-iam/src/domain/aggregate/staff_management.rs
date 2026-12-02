//! Target staff commands. Scope is supplied by the verified transport, never by these bodies.
use flare_admin_kernel::{Error, Result, required};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateEmployee {
    pub username: String,
    pub display_name: String,
    pub password: String,
    pub avatar: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateEmployee {
    pub display_name: Option<String>,
    pub is_active: Option<bool>,
    pub avatar: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
}
pub fn validate_password(password: &str) -> Result<()> {
    if !(6..=256).contains(&password.len()) {
        return Err(Error::bad("password must contain 6–256 bytes"));
    }
    Ok(())
}
pub fn validate_profile(input: &UpdateEmployee) -> Result<()> {
    if let Some(name) = &input.display_name {
        required(name, "display_name", 128)?;
    }
    for (value, max) in [
        (&input.avatar, 2048),
        (&input.phone, 64),
        (&input.email, 254),
    ] {
        if value.as_ref().is_some_and(|s| s.len() > max) {
            return Err(Error::bad("profile field exceeds limit"));
        }
    }
    Ok(())
}
impl CreateEmployee {
    pub fn validate(&self) -> Result<()> {
        required(&self.username, "username", 128)?;
        validate_password(&self.password)?;
        validate_profile(&UpdateEmployee {
            display_name: Some(self.display_name.clone()),
            avatar: self.avatar.clone(),
            phone: self.phone.clone(),
            email: self.email.clone(),
            ..Default::default()
        })
    }
}

pub struct NewBinding {
    pub role_id: String,
    pub expires_at: Option<i64>,
}

pub struct RoleDefinition {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
}
impl RoleDefinition {
    pub fn validate(&self) -> Result<()> {
        required(&self.code, "role code", 64)?;
        required(&self.name, "role name", 128)?;
        if !self
            .code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || self.description.as_ref().is_some_and(|s| s.len() > 2048)
        {
            return Err(Error::bad("invalid role metadata"));
        }
        // Built-in identity is immutable. Custom labels cannot impersonate it.
        if matches!(
            self.code.to_ascii_lowercase().as_str(),
            "platform_admin"
                | "security_officer"
                | "platform_auditor"
                | "tenant_owner"
                | "tenant_admin"
                | "viewer"
                | "super_admin"
                | "admin"
        ) {
            return Err(Error::bad("reserved role code"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bodies_cannot_set_scope_builtin_or_security_attributes() {
        assert!(
            serde_json::from_value::<UpdateEmployee>(
                serde_json::json!({"attrs":{"must_change_password":false}})
            )
            .is_err()
        );
        for code in ["tenant_owner", "PLATFORM_ADMIN", "super_admin", "admin"] {
            assert!(
                RoleDefinition {
                    code: code.into(),
                    name: "x".into(),
                    description: None
                }
                .validate()
                .is_err()
            );
        }
        assert!(
            RoleDefinition {
                code: "moderator".into(),
                name: "Moderator".into(),
                description: None
            }
            .validate()
            .is_ok()
        );
        assert!(validate_password("short").is_err());
        assert!(validate_password("123456").is_ok());
        assert!(validate_password(&"a".repeat(256)).is_ok());
        assert!(validate_password(&"a".repeat(257)).is_err());
    }
}
