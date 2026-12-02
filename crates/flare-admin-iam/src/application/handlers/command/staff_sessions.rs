//! Cookie staff sessions (v4 R1-1): refresh families, access-token revocation and personal
//! access tokens. The access JWT itself is signed and verified by `flare_admin_iam::domain::aggregate::staff_session`;
//! this module owns the stateful side: start, rotate (generation compare-and-set), revoke and
//! the PAT lifecycle. Timestamps are UTC milliseconds, hashes are lowercase SHA-256 hex.
use crate::domain::aggregate::staff_session::{
    StaffSessionIdentity, StaffSessionVerifier, VerifiedStaffSession,
};
use crate::domain::read_repo::StaffAuthorityReadModel;
use crate::domain::write_repo::StaffSessionStore;
use crate::domain::{Actor, fingerprint};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use flare_admin_kernel::{Error, Result};

/// Bearer prefix that distinguishes a personal access token from an HS256 session token.
pub const PAT_PREFIX: &str = "flare_pat_";
pub const PAT_NAME_MAX: usize = 64;
pub const PAT_MAX_PER_USER: i64 = 20;
pub const PAT_DEFAULT_TTL_DAYS: i64 = 90;
pub const PAT_MAX_TTL_DAYS: i64 = 365;
/// Rows kept after revocation or expiry so the token list can show what ended and when.
pub const PAT_HISTORY_MS: i64 = 30 * 86_400_000;

/// 32 random bytes as canonical unpadded base64url (43 characters): refresh nonces, CSRF nonces
/// and the secret half of a personal access token.
pub fn random_nonce() -> String {
    use rand::RngCore;
    let mut bytes = [0_u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn new_personal_token() -> String {
    format!("{PAT_PREFIX}{}", random_nonce())
}

/// Who a presented staff credential is, and what a verified staff member's session carries.
/// Each check reads IAM fresh: a signed token or gateway context is never a grant by itself.
pub struct StaffSessionQueries<'a, S: ?Sized, A: ?Sized> {
    pub sessions: &'a S,
    pub authority: &'a A,
}

impl<S: StaffSessionStore + ?Sized, A: StaffAuthorityReadModel + ?Sized>
    StaffSessionQueries<'_, S, A>
{
    /// A cookie access token: signature, header and clock, then the family must be live and the
    /// token the one currently paired with it (not revoked).
    pub async fn cookie_session(
        &self,
        verifier: &StaffSessionVerifier,
        token: &str,
        now_secs: u64,
    ) -> Result<(Actor, VerifiedStaffSession)> {
        let session = verifier
            .verify_at(token, now_secs)
            .map_err(|_| Error::Unauthorized)?;
        let claims = session.as_claims();
        let actor = self
            .sessions
            .access_actor(&claims.sid, &claims.jti, &claims.sub)
            .await?
            .ok_or(Error::Unauthorized)?;
        Ok((actor, session))
    }

    /// A Bearer is a staff credential only as a live personal token; returns its id.
    pub async fn personal_token(&self, token: &str, now_ms: i64) -> Result<(Actor, String)> {
        if !token.starts_with(PAT_PREFIX) {
            return Err(Error::Unauthorized);
        }
        self.sessions
            .personal_token_actor(&fingerprint(token), now_ms)
            .await?
            .ok_or(Error::Unauthorized)
    }

    pub async fn identity(&self, actor: &Actor) -> Result<StaffSessionIdentity> {
        self.authority
            .authority(&actor.id, actor.tenant_id.as_deref())
            .await?
            .session_identity(&actor.id)
            .map_err(|_| Error::Unavailable)
    }

    pub async fn permissions(&self, actor: &Actor) -> Result<Vec<String>> {
        Ok(self
            .authority
            .authority(&actor.id, actor.tenant_id.as_deref())
            .await?
            .visible_permissions())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonces_are_canonical_and_distinct() {
        let a = random_nonce();
        let b = random_nonce();
        assert_ne!(a, b);
        for nonce in [&a, &b] {
            assert_eq!(nonce.len(), 43);
            assert!(flare_admin_iam::domain::aggregate::staff_session::canonical_csrf_nonce(nonce));
        }
        let token = new_personal_token();
        assert!(token.starts_with(PAT_PREFIX));
        assert_eq!(token.len(), PAT_PREFIX.len() + 43);
    }
}
