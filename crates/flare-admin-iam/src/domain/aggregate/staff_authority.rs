//! A staff member's fresh authority (one IAM snapshot) and the session rules read from it:
//! the identity a session or delegation carries,
//! and the permissions a caller may see.
use super::super::Actor;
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
    /// Display/ownership classification only. Authorization always uses effective permissions.
    pub fn actor(&self, subject: &str) -> Actor {
        let priority = [
            "platform_admin",
            "security_officer",
            "platform_auditor",
            "tenant_owner",
            "tenant_admin",
            "viewer",
        ];
        Actor {
            id: subject.into(),
            name: self.username.clone(),
            tenant_id: self.tenant_id.clone(),
            role: priority
                .into_iter()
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
