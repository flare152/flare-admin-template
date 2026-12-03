//! Binding invariants; identifiers and scope are explicit, not actor metadata.
use crate::IamCoreError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindingScope {
    Platform,
    Tenant(String),
}
impl BindingScope {
    pub fn tenant(id: &str) -> Result<Self, IamCoreError> {
        if id.is_empty()
            || id.len() > 20
            || !id.bytes().all(|b| b.is_ascii_digit())
            || id
                .parse::<u64>()
                .ok()
                .is_none_or(|n| n == 0 || n.to_string() != id)
        {
            return Err(IamCoreError::Validation("invalid binding tenant".into()));
        }
        Ok(Self::Tenant(id.into()))
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Platform => "platform",
            Self::Tenant(_) => "tenant",
        }
    }
    pub fn id(&self) -> &str {
        match self {
            Self::Platform => "",
            Self::Tenant(id) => id,
        }
    }
    pub fn validate_target(
        &self,
        role_scope: &str,
        role_tenant: Option<&str>,
        subject_tenant: Option<&str>,
    ) -> Result<(), IamCoreError> {
        let valid = match self {
            Self::Platform => {
                role_scope == "platform" && role_tenant.is_none() && subject_tenant.is_none()
            }
            Self::Tenant(id) => {
                role_scope == "tenant"
                    && role_tenant == Some(id.as_str())
                    && subject_tenant.is_none_or(|home| home == id)
            }
        };
        if valid {
            Ok(())
        } else {
            Err(IamCoreError::Validation("binding scope mismatch".into()))
        }
    }
}

pub fn valid_at(expires_at: Option<i64>, now_ms: i64) -> bool {
    expires_at.is_none_or(|at| at > now_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn platform_binding_cannot_target_tenant_staff_or_tenant_role() {
        let s = BindingScope::Platform;
        assert!(s.validate_target("platform", None, None).is_ok());
        assert!(s.validate_target("platform", None, Some("1")).is_err());
        assert!(s.validate_target("tenant", Some("1"), None).is_err());
    }
    #[test]
    fn tenant_binding_matches_role_not_an_untrusted_scope_hint() {
        let s = BindingScope::tenant("1").unwrap();
        assert!(s.validate_target("tenant", Some("1"), Some("1")).is_ok());
        // A platform employee can legitimately own an tenant. Scope remains explicit.
        assert!(s.validate_target("tenant", Some("1"), None).is_ok());
        assert!(s.validate_target("tenant", Some("2"), Some("1")).is_err());
        assert!(s.validate_target("tenant", Some("1"), Some("2")).is_err());
        assert!(s.validate_target("platform", None, None).is_err());
    }
    #[test]
    fn expiry_boundary_is_exclusive() {
        assert!(valid_at(None, 100));
        assert!(valid_at(Some(101), 100));
        assert!(!valid_at(Some(100), 100));
        assert!(!valid_at(Some(99), 100));
    }
    #[test]
    fn tenant_ids_are_canonical_token_ids() {
        for id in ["", "0", "01", "abc", "18446744073709551616"] {
            assert!(BindingScope::tenant(id).is_err());
        }
        assert!(BindingScope::tenant("18446744073709551615").is_ok());
    }
}
