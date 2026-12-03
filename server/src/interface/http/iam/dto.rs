//! Request bodies of the iam routes (wire DTOs, layout §3 C4) and their commands.
#![allow(unused_imports)]
use flare_admin_iam::api::JitElevation;
use flare_admin_iam::api::{ChangePasswordCommand, SavePermissionCommand};
use flare_admin_iam::api::{NewBinding, RoleDefinition};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JitRequest {
    pub role_id: String,
    pub duration_minutes: u16,
    pub reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleInput {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BindingInput {
    pub role_id: String,
    pub expires_at: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PermissionInput {
    pub permission_codes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PasswordInput {
    pub password: String,
}

impl From<JitRequest> for JitElevation {
    fn from(v: JitRequest) -> Self {
        Self {
            role_id: v.role_id,
            duration_minutes: v.duration_minutes,
            reason: v.reason,
        }
    }
}

impl From<RoleInput> for RoleDefinition {
    fn from(v: RoleInput) -> Self {
        Self {
            code: v.code,
            name: v.name,
            description: v.description,
        }
    }
}

impl From<BindingInput> for NewBinding {
    fn from(v: BindingInput) -> Self {
        Self {
            role_id: v.role_id,
            expires_at: v.expires_at,
        }
    }
}

impl From<PermissionInput> for SavePermissionCommand {
    fn from(v: PermissionInput) -> Self {
        Self {
            permission_codes: v.permission_codes,
        }
    }
}

impl From<PasswordInput> for ChangePasswordCommand {
    fn from(v: PasswordInput) -> Self {
        Self {
            password: v.password,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bodies_reject_fields_the_server_derives() {
        assert!(serde_json::from_value::<JitRequest>(serde_json::json!({"role_id":"1","duration_minutes":5,"reason":"x","subject_id":"other"})).is_err());
        assert!(
            serde_json::from_value::<BindingInput>(
                serde_json::json!({"role_id":"1","tenant_id":"2"})
            )
            .is_err()
        );
    }
}
