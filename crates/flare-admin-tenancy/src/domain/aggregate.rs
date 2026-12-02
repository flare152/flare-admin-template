//! The tenant aggregate's inputs and invariants. A tenant is created together with its owner.
use flare_admin_iam::api::CreateEmployee;
use flare_admin_kernel::{Error, Result};

pub const TENANTS_READ: &str = "catalog:tenants:read";
pub const TENANTS_CREATE: &str = "catalog:tenants:create";
pub const TENANTS_UPDATE: &str = "catalog:tenants:update";
pub struct CreateTenant {
    pub code: String,
    pub name: String,
    pub owner: InitialOwner,
}
pub struct InitialOwner {
    pub username: String,
    pub display_name: String,
    pub password: String,
    pub phone: Option<String>,
    pub email: Option<String>,
}
impl InitialOwner {
    fn validate(&self) -> Result<()> {
        CreateEmployee {
            username: self.username.clone(),
            display_name: self.display_name.clone(),
            password: self.password.clone(),
            avatar: None,
            phone: self.phone.clone(),
            email: self.email.clone(),
        }
        .validate()
    }
}
pub struct UpdateTenant {
    pub name: Option<String>,
    pub is_active: Option<bool>,
    pub revision: i32,
}
pub fn name(value: &str) -> Result<&str> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 100 || value.chars().any(char::is_control) {
        return Err(Error::bad("name must contain 1..100 printable characters"));
    }
    Ok(value)
}
pub fn code(value: &str) -> Result<&str> {
    let value = value.trim();
    if !(2..=48).contains(&value.len())
        || !value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Err(Error::bad(
            "tenant code must be 2..48 lowercase ASCII characters",
        ));
    }
    Ok(value)
}
pub fn request_key(value: &str) -> Result<&str> {
    if value.len() > 64 || uuid::Uuid::parse_str(value).is_err() {
        return Err(Error::bad("Idempotency-Key must be a UUID"));
    }
    Ok(value)
}
impl CreateTenant {
    pub fn validate(&self) -> Result<()> {
        code(&self.code)?;
        name(&self.name)?;
        self.owner.validate()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn target_inputs_reject_identity_or_permission_injection() {
        assert!(code("tenant_good-1").is_ok());
        for value in ["A", "UPPER", "a/b", "x"] {
            assert!(code(value).is_err());
        }
        assert!(name(" \n ").is_err());
        assert!(name("x\ny").is_err());
        assert!(request_key("repeat-me").is_err());
    }
}
