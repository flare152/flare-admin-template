use super::staff_authority::StaffAuthority;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

mod credential_binding;
pub(crate) use credential_binding::CredentialGeneration;
pub use credential_binding::ResourceCredentialScope;

/// Current grant and credential material for one explicitly trusted scope.
/// Digests are private verifier inputs. This view has no debug or HTTP representation.
pub struct AuthorizationSnapshot {
    pub version: AuthorizationVersion,
    /// One bounded list per scope, intersected with each employee's resource ids.
    pub active_resource_ids: Vec<String>,
    pub grants: Vec<SubjectGrant>,
    pub token_digests: Vec<PersonalTokenDigest>,
}

/// The existing permission epoch and a strong validator for the precise scope snapshot.
/// Token revocation, expiration and changes to owned resources can change the validator
/// independently of the permission epoch. Use equality of both values for a watch.
#[derive(Clone, PartialEq, Eq)]
pub struct AuthorizationVersion {
    pub permission_epoch: u64,
    pub revision: [u8; 32],
}

/// Deployment-wide session revocations for a trusted verifier.
pub struct SessionRevocations {
    pub permission_epoch: u64,
    pub jtis: Vec<String>,
}

/// Scope of one current credential read, never a transferable permission.
pub struct CredentialResource {
    pub native_builtin_keys: BTreeSet<String>,
    pub revision: u64,
    pub expires_at_ms: i64,
}

#[derive(Serialize)]
pub struct SubjectGrant {
    pub subject_id: String,
    /// Effective built-in keys of employees of this tenant. Always empty for delegates.
    pub native_builtin_keys: BTreeSet<String>,
    pub roles: Vec<String>,
    pub permissions: BTreeSet<String>,
    /// Empty for platform scope. Tenant scope only covers these resources.
    pub resource_ids: Vec<String>,
    pub expires_at_ms: Option<i64>,
    pub must_change_password: bool,
}

impl SubjectGrant {
    pub(crate) fn from_authority(
        subject_id: String,
        mut authority: StaffAuthority,
        native: bool,
    ) -> Self {
        if authority.must_change_password {
            authority.role_ids.clear();
            authority.permissions.clear();
            authority.resource_ids.clear();
        }
        authority.role_ids.sort_unstable();
        authority.resource_ids.sort_unstable();
        authority.resource_ids.dedup();
        Self {
            subject_id,
            native_builtin_keys: if native && !authority.role_ids.is_empty() {
                authority.builtin_keys
            } else {
                BTreeSet::new()
            },
            roles: authority.role_ids,
            permissions: authority.permissions,
            resource_ids: authority.resource_ids,
            expires_at_ms: authority.earliest_expiry_ms,
            must_change_password: authority.must_change_password,
        }
    }
}

#[derive(Serialize)]
pub struct PersonalTokenDigest {
    pub token_id: String,
    pub subject_id: String,
    pub digest: String,
    pub expires_at_ms: i64,
}

impl AuthorizationSnapshot {
    pub(crate) fn new(
        permission_epoch: u64,
        scope_id: &str,
        grants: Vec<SubjectGrant>,
        token_digests: Vec<PersonalTokenDigest>,
        active_resource_ids: Vec<String>,
    ) -> flare_admin_kernel::Result<Self> {
        let encoded =
            serde_json::to_vec(&(scope_id, &grants, &token_digests, &active_resource_ids))
                .map_err(|_| flare_admin_kernel::Error::Unavailable)?;
        Ok(Self {
            version: AuthorizationVersion {
                permission_epoch,
                revision: Sha256::digest(encoded).into(),
            },
            active_resource_ids,
            grants,
            token_digests,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validators_distinguish_scope_and_token_revocation_without_a_role_change() {
        let current = |scope, revoked| {
            let tokens = if revoked {
                Vec::new()
            } else {
                vec![PersonalTokenDigest {
                    token_id: "1".into(),
                    subject_id: "2".into(),
                    digest: "a".repeat(64),
                    expires_at_ms: 1000,
                }]
            };
            AuthorizationSnapshot::new(7, scope, Vec::new(), tokens, Vec::new())
                .unwrap()
                .version
        };
        assert!(current("1001", false) == current("1001", false));
        assert!(current("1001", false) != current("1002", false));
        assert!(current("1001", false) != current("1001", true));
        assert_eq!(current("1001", false).permission_epoch, 7);
    }

    #[test]
    fn availability_changes_the_snapshot_even_without_a_role_change() {
        let version = |ids| {
            AuthorizationSnapshot::new(7, "1001", vec![], vec![], ids)
                .unwrap()
                .version
        };
        assert!(version(vec!["a".into()]) != version(vec![]));
    }

    #[test]
    fn a_pending_password_change_yields_no_roles_permissions_or_resources() {
        let authority = StaffAuthority {
            username: "fixture".into(),
            tenant_id: Some("1001".into()),
            resource_ids: vec!["resource".into()],
            now_ms: 0,
            role_ids: vec!["2".into()],
            permissions: BTreeSet::from(["resource:read".into()]),
            builtin_keys: BTreeSet::from(["manager".into()]),
            earliest_expiry_ms: Some(1000),
            permission_version: 7,
            must_change_password: true,
        };
        let grant = SubjectGrant::from_authority("1".into(), authority, true);
        assert!(grant.native_builtin_keys.is_empty());
        assert!(grant.must_change_password);
        assert!(grant.roles.is_empty());
        assert!(grant.permissions.is_empty());
        assert!(grant.resource_ids.is_empty());
    }
}
