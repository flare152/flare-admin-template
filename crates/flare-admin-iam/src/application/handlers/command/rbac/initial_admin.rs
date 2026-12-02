//! IAM-owned pre-transaction preparation; not authentication or permission proof.
//! Tenant creation and admission share this preparation; no SQL or cleartext persistence.
use crate::IamCoreError;
use crate::application::handlers::command::rbac::dto::{
    PreparedTenantInitialAdmin, TenantInitialAdminPayload,
};

/// Single-consumer delivery value. Never Clone/Debug/serde or a persisted DTO.
/// Consuming into a String is explicit; this type does not promise memory zeroization.
pub struct InitialAdminPassword(String);
impl InitialAdminPassword {
    pub fn into_string(self) -> String {
        self.0
    }
}

/// The hash and delivery value are prepared from the same owned payload once.
/// The role is always tenant_owner; no caller-selected prototype admin role is admitted.
pub struct PreparedInitialAdmin {
    admin: PreparedTenantInitialAdmin,
    password: InitialAdminPassword,
}
impl PreparedInitialAdmin {
    /// Consume the hashed Owner input when the outer command owns credential delivery.
    pub fn into_admin(self) -> PreparedTenantInitialAdmin {
        self.admin
    }
    /// Consumes this owner preparation, never clones the delivery value.
    /// A composition keeps the password private until its confirmed outer COMMIT.
    pub fn into_parts(self) -> (PreparedTenantInitialAdmin, InitialAdminPassword) {
        (self.admin, self.password)
    }
}

/// Validate and hash the first tenant Owner before entering the business transaction.
pub async fn prepare_initial_admin(
    a: TenantInitialAdminPayload,
) -> Result<PreparedInitialAdmin, IamCoreError> {
    let username = a.username.trim();
    let password = a.password.as_str();
    if username.is_empty() || username.len() > 128 || username.chars().any(char::is_control) {
        return Err(IamCoreError::Validation(
            "error.iam.initial_admin_username_and_password_required".into(),
        ));
    }
    if !a.attrs.is_object() {
        return Err(IamCoreError::Validation(
            "error.iam.initial_admin_attrs_must_be_a_json_object".into(),
        ));
    }
    crate::domain::aggregate::staff_management::validate_password(password)
        .map_err(|_| IamCoreError::Validation("invalid initial Owner password".into()))?;
    if !matches!(a.role_code.trim(), "" | "tenant_owner") {
        return Err(IamCoreError::Validation(
            "initial staff must be tenant_owner".into(),
        ));
    }
    let display_name = a
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(username)
        .to_string();
    let hash =
        flare_admin_iam::application::handlers::command::crypto::hash_password(password).await?;
    let admin = PreparedTenantInitialAdmin {
        id: flare_admin_kernel::snowflake::global_next_id_string()
            .map_err(|_| IamCoreError::ExternalService("ID lease unavailable".into()))?,
        username: username.to_string(),
        password_hash: hash,
        display_name,
        phone: a
            .phone
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        email: a
            .email
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        attrs: a.attrs,
        role_code: "tenant_owner".into(),
    };
    Ok(PreparedInitialAdmin {
        admin,
        password: InitialAdminPassword(a.password),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_admin_kernel::snowflake::{IdSource, install_source};
    use serde_json::json;

    struct FixtureIds;

    impl IdSource for FixtureIds {
        fn is_retired(&self) -> bool {
            false
        }

        fn next_id_string(&self) -> flare_admin_kernel::Result<String> {
            Ok("12345".into())
        }
    }

    fn input() -> TenantInitialAdminPayload {
        TenantInitialAdminPayload {
            username: " admin ".into(),
            password: " fixture password ".into(),
            display_name: Some("  ".into()),
            phone: Some(" 123 ".into()),
            email: Some(" owner@example.invalid ".into()),
            attrs: json!({"must_change_password":true,"nested":{"keep":1}}),
            role_code: "  ".into(),
        }
    }
    #[tokio::test]
    async fn initial_preparation_preserves_defaults_and_binds_delivered_password_to_hash() {
        install_source(std::sync::Arc::new(FixtureIds)).unwrap();
        let prepared = prepare_initial_admin(input()).await.unwrap();
        let (admin, password) = prepared.into_parts();
        let password = password.into_string();
        assert_eq!(admin.username, "admin");
        assert_eq!(admin.display_name, "admin");
        assert_eq!(admin.role_code, "tenant_owner");
        assert_eq!(admin.phone.as_deref(), Some("123"));
        assert_eq!(admin.email.as_deref(), Some("owner@example.invalid"));
        assert_eq!(
            admin.attrs,
            json!({"must_change_password":true,"nested":{"keep":1}})
        );
        assert!(
            flare_admin_iam::application::handlers::command::crypto::verify_password(
                &password,
                &admin.password_hash
            )
            .await
        );
        assert!(
            !flare_admin_iam::application::handlers::command::crypto::verify_password(
                password.trim(),
                &admin.password_hash
            )
            .await
        );
        assert!(flare_admin_kernel::ids::is_decimal_id_string(&admin.id));
    }
    #[tokio::test]
    async fn initial_preparation_rejects_missing_credentials_and_nonobject_attrs() {
        let mut value = input();
        value.username = " ".into();
        assert!(prepare_initial_admin(value).await.is_err());
        let mut value = input();
        value.password.clear();
        assert!(prepare_initial_admin(value).await.is_err());
        let mut value = input();
        value.password = "short".into();
        assert!(prepare_initial_admin(value).await.is_err());
        for role in ["admin", "super_admin", "platform_admin", "im_admin"] {
            let mut value = input();
            value.role_code = role.into();
            assert!(prepare_initial_admin(value).await.is_err());
        }
        let mut value = input();
        value.attrs = serde_json::Value::Null;
        assert!(prepare_initial_admin(value).await.is_err());
    }
}
