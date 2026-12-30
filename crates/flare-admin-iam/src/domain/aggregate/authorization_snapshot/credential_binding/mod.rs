//! Opaque credential references for a single protected resource permission.
//! The signed request identifies the caller. A reference alone grants nothing.

use crate::domain::aggregate::staff_session::{StaffResources, VerifiedStaffSession};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// Values from the verified request, including the gateway's current permission
/// epoch. A later recheck must use that exact epoch and the original reference.
#[derive(Clone, Copy)]
pub struct ResourceCredentialScope<'a> {
    pub subject: &'a str,
    pub tenant: &'a str,
    pub resource_id: &'a str,
    pub permission_epoch: u64,
}

impl ResourceCredentialScope<'_> {
    pub fn session_reference(&self, session: &VerifiedStaffSession) -> Option<String> {
        let claims = session.as_claims();
        if claims.sub != self.subject
            || claims.tenant_id.as_deref() != Some(self.tenant)
            || claims.must_change_password
            || claims.perm_v == 0
            || claims.perm_v > self.permission_epoch
            || !matches!(&claims.resources, StaffResources::List(ids) if ids.iter().any(|id| id == self.resource_id))
        {
            return None;
        }
        let until = i64::try_from(claims.exp).ok()?.checked_mul(1000)?;
        self.reference(&format!("session:{}", claims.sid), &claims.jti, until)
    }

    /// Only for a personal token already matched by the trusted verifier.
    /// Neither its secret nor the verifier digest is copied into the reference.
    pub fn personal_token_reference(
        &self,
        id: &str,
        verified_digest: &[u8; 32],
        expires_at_ms: i64,
    ) -> Option<String> {
        let digest = sha2::digest::Output::<Sha256>::from(*verified_digest);
        self.reference(&format!("pat:{id}"), &format!("{digest:x}"), expires_at_ms)
    }

    fn reference(&self, lookup: &str, generation: &str, until: i64) -> Option<String> {
        if self.permission_epoch == 0
            || until <= 0
            || [self.subject, self.tenant, self.resource_id]
                .iter()
                .any(|id| {
                    id.is_empty()
                        || *id == "*"
                        || id.trim() != *id
                        || id.chars().any(char::is_control)
                })
        {
            return None;
        }
        let key = CredentialGeneration::lookup(lookup)?;
        match key {
            CredentialGeneration::Session(_) if !session_identifier(generation) => return None,
            CredentialGeneration::Personal(_) if !digest_text(generation) => return None,
            _ => {}
        }
        // A domain-separated validator of the exact generation and grant.
        // The reference retains the existing indexed, non-bearer lookup key.
        let encoded = serde_json::to_vec(&(
            "staff-resource-credential",
            self.subject,
            self.tenant,
            self.resource_id,
            self.permission_epoch,
            lookup,
            generation,
            until,
        ))
        .ok()?;
        Some(format!("bound:{lookup}:{:x}", Sha256::digest(encoded)))
    }

    pub(crate) fn matches(
        &self,
        reference: &str,
        current: &str,
        until: i64,
        revision: u64,
    ) -> bool {
        self.permission_epoch == revision
            && CredentialGeneration::parse(reference)
                .and_then(|(lookup, _)| self.reference(lookup, current, until))
                .is_some_and(|expected| bool::from(expected.as_bytes().ct_eq(reference.as_bytes())))
    }
}

fn session_identifier(value: &str) -> bool {
    uuid::Uuid::parse_str(value)
        .is_ok_and(|id| id.get_version_num() == 4 && id.to_string() == value)
}

fn digest_text(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub(crate) enum CredentialGeneration<'a> {
    Session(&'a str),
    Personal(&'a str),
}

impl<'a> CredentialGeneration<'a> {
    fn lookup(value: &'a str) -> Option<Self> {
        match value.split_once(':')? {
            ("session", id) if session_identifier(id) => Some(Self::Session(id)),
            ("pat", id) if id.len() <= 20 && flare_admin_kernel::ids::is_decimal_id_string(id) => {
                Some(Self::Personal(id))
            }
            _ => None,
        }
    }

    pub(crate) fn parse(reference: &'a str) -> Option<(&'a str, Self)> {
        if reference.len() > 256 {
            return None;
        }
        let (lookup, digest) = reference.strip_prefix("bound:")?.rsplit_once(':')?;
        if !digest_text(digest) {
            return None;
        }
        Some((lookup, Self::lookup(lookup)?))
    }
}

#[cfg(test)]
mod tests;
