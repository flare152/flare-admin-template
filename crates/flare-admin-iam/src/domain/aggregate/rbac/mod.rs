pub mod builtin_roles;
pub mod role_binding;
pub mod tenant_pool_policy;

pub use tenant_pool_policy::{
    register_tenant_pool_forbidden_codes, tenant_permission_pool_forbidden_code,
    tenant_pool_forbidden_codes,
};

use flare_admin_iam::IamCoreError;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TenantId(String);

impl TenantId {
    pub fn parse(raw: &str) -> Result<Self, IamCoreError> {
        let v = raw.trim();
        if v.is_empty() {
            return Err(IamCoreError::Validation(
                "error.iam.tenant_id_required".into(),
            ));
        }
        Ok(Self(v.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UserSub(String);

impl UserSub {
    pub fn parse(raw: &str) -> Result<Self, IamCoreError> {
        let v = raw.trim();
        if v.is_empty() {
            return Err(IamCoreError::Validation(
                "error.iam.user_sub_required".into(),
            ));
        }
        Ok(Self(v.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PermissionCode(String);

impl PermissionCode {
    pub fn from_obj_act(obj: &str, act: &str) -> Result<Self, IamCoreError> {
        let obj = obj.trim();
        let act = act.trim();
        if obj.is_empty() || act.is_empty() {
            return Err(IamCoreError::Validation(
                "error.iam.obj_act_required".into(),
            ));
        }
        Ok(Self(format!("{obj}:{act}")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}
