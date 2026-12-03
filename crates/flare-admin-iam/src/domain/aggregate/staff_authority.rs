//! A staff member's fresh authority (one IAM snapshot) and the session rules read from it:
//! the identity a session or delegation carries,
//! and the permissions a caller may see.
use super::super::Actor;
use super::rbac::permission_catalog::PermissionCatalog;
use super::staff_session::{AllResources, StaffResources, StaffSessionError, StaffSessionIdentity};
use serde::Deserialize;
use std::collections::BTreeSet;

/// One statement/snapshot for account, role IDs, effective grants and deadline.
/// `earliest_expiry_ms` MUST bound the issued access token at cutover; a roles[]
/// claim alone cannot encode a per-subject binding expiry in a shared RoleBundle.
#[derive(Debug, Deserialize)]
pub struct StaffAuthority {
    pub username: String,
    pub tenant_id: Option<String>,
    pub resource_ids: Vec<String>,
    pub now_ms: i64,
    pub role_ids: Vec<String>,
    pub permissions: BTreeSet<String>,
    pub builtin_keys: BTreeSet<String>,
    pub earliest_expiry_ms: Option<i64>,
    pub permission_version: i64,
    pub must_change_password: bool,
}

impl StaffAuthority {
    /// Display/ownership classification only: the first built-in role the staff member holds,
    /// in the catalog's declared order. Authorization always uses effective permissions.
    pub fn actor(&self, subject: &str, catalog: &PermissionCatalog) -> Actor {
        Actor {
            id: subject.into(),
            name: self.username.clone(),
            tenant_id: self.tenant_id.clone(),
            role: catalog
                .builtin_roles()
                .rules()
                .map(|rule| rule.key.as_str())
                .find(|key| self.builtin_keys.contains(*key))
                .unwrap_or("custom")
                .into(),
            must_change_password: self.must_change_password,
        }
    }
}

impl StaffAuthority {
    /// The identity projected into a session or delegation: role ids as the role bundle names
    /// them, the tenant's applications, and the bundle version the gateway compares
    /// against. A pending password change carries no roles and no applications.
    pub fn session_identity(
        self,
        subject: &str,
    ) -> Result<StaffSessionIdentity, StaffSessionError> {
        let (roles, resources) = if self.must_change_password {
            (Vec::new(), StaffResources::List(Vec::new()))
        } else {
            let resources = if self.tenant_id.is_none() {
                StaffResources::All(AllResources::All)
            } else {
                StaffResources::List(self.resource_ids)
            };
            (self.role_ids, resources)
        };
        Ok(StaffSessionIdentity {
            sub: subject.to_owned(),
            tenant_id: self.tenant_id,
            roles,
            resources,
            perm_v: u64::try_from(self.permission_version)
                .map_err(|_| StaffSessionError::InvalidClaims)?,
            must_change_password: self.must_change_password,
        })
    }

    /// A pending password change holds no permission.
    pub fn visible_permissions(self) -> Vec<String> {
        if self.must_change_password {
            return Vec::new();
        }
        self.permissions.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The template catalog with a host built-in role appended after its own.
    fn catalog() -> PermissionCatalog {
        let mut document: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../contracts/admin/permissions.catalog.json"
        ))
        .unwrap();
        document["builtin_roles"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"key":"im_operator","name":"IM operator",
                "scope_type":"tenant","restrict_to_pool":true,"allow":[{"kind":"pool"}],"deny":[]}));
        PermissionCatalog::parse(document.to_string().leak()).unwrap()
    }

    fn holding(keys: &[&str]) -> StaffAuthority {
        StaffAuthority {
            username: "fixture".into(),
            tenant_id: Some("1001".into()),
            resource_ids: Vec::new(),
            now_ms: 0,
            role_ids: vec!["1".into()],
            permissions: BTreeSet::new(),
            builtin_keys: keys.iter().map(|key| key.to_string()).collect(),
            earliest_expiry_ms: None,
            permission_version: 0,
            must_change_password: false,
        }
    }

    #[test]
    fn the_display_role_follows_the_catalog_declaration_order() {
        let catalog = catalog();
        let role = |keys: &[&str]| holding(keys).actor("2", &catalog).role;
        assert_eq!(role(&["im_operator"]), "im_operator");
        assert_eq!(role(&["im_operator", "viewer"]), "viewer");
        assert_eq!(role(&["tenant_admin", "tenant_owner"]), "tenant_owner");
        assert_eq!(
            role(&["security_officer", "platform_auditor"]),
            "security_officer"
        );
        assert_eq!(role(&["unknown"]), "custom");
    }
}
