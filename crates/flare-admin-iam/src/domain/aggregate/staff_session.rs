//! R1 staff access tokens. Signing and public-only verification are deliberately
//! separate. This is not a refresh-token, PAT, RoleBundle, or permission resolver.
//! See docs/R1-staff-session-contract.md before connecting an HTTP boundary.

use std::collections::{BTreeMap, HashSet};

use super::super::{Actor, aggregate::refresh_lifetime::RefreshLifetime};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use flare_admin_kernel::jwt::{EdDsaKeyRing, EdDsaSigner, JwtError};
use serde::{Deserialize, Deserializer, Serialize};

pub const STAFF_ISSUER: &str = "flare-platform";
pub const STAFF_AUDIENCE: &str = "flare-admin";
pub const STAFF_ACCESS_TTL_SECONDS: u64 = 900;
/// A delegation covers one server-to-server read; it is never handed to a browser.
pub const STAFF_DELEGATION_TTL_SECONDS: u64 = 60;
/// Leave space for the name and attributes under the browser's cookie size bound.
pub const MAX_STAFF_ACCESS_TOKEN_BYTES: usize = 3_500;

/// An IAM clock decision, never a user-supplied TTL. Binding milliseconds must
/// be rounded DOWN before construction, so JWT precision cannot extend a grant.
#[derive(Clone, Copy)]
pub struct StaffAccessWindow {
    issued_at: u64,
    expires_at: u64,
}
impl StaffAccessWindow {
    pub fn new(now: u64, binding_deadline: Option<u64>) -> Result<Self, StaffSessionError> {
        let maximum = now
            .checked_add(STAFF_ACCESS_TTL_SECONDS)
            .ok_or(StaffSessionError::InvalidClaims)?;
        let expires_at = binding_deadline.map_or(maximum, |deadline| deadline.min(maximum));
        if now == 0 || expires_at <= now {
            return Err(StaffSessionError::InvalidClaims);
        }
        Ok(Self {
            issued_at: now,
            expires_at,
        })
    }
    pub fn issued_at(self) -> u64 {
        self.issued_at
    }
    pub fn expires_at(self) -> u64 {
        self.expires_at
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StaffSessionError {
    #[error("invalid IAM key configuration")]
    InvalidKey,
    #[error("invalid staff token header")]
    InvalidHeader,
    #[error("invalid staff token signature or claims")]
    InvalidToken,
    #[error("invalid staff session identity")]
    InvalidIdentity,
    #[error("invalid staff session claims")]
    InvalidClaims,
    #[error("staff session token expired")]
    Expired,
    #[error("staff session token not yet valid")]
    NotYetValid,
    #[error("staff session token exceeds cookie budget")]
    TooLarge,
}

impl From<JwtError> for StaffSessionError {
    fn from(e: JwtError) -> Self {
        match e {
            JwtError::InvalidKey => Self::InvalidKey,
            JwtError::InvalidHeader => Self::InvalidHeader,
            JwtError::InvalidToken => Self::InvalidToken,
            JwtError::TooLarge => Self::TooLarge,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum AllResources {
    #[serde(rename = "*")]
    All,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum StaffResources {
    All(AllResources),
    List(Vec<String>),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum StaffKind {
    #[serde(rename = "staff")]
    Staff,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum StaffSessionUse {
    #[serde(rename = "session")]
    Session,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub enum StaffDelegationUse {
    #[serde(rename = "delegation")]
    Delegation,
}

/// The platform's Bearer to the gateway admin partition when it reads on behalf of one staff
/// principal: the session claims without the session, CSRF and password-change bindings
/// (`flare-im-server-control-auth::staff_session::StaffDelegationClaims` verifies it).
#[derive(Serialize)]
struct StaffDelegationClaims {
    iss: &'static str,
    aud: &'static str,
    sub: String,
    kind: StaffKind,
    token_use: StaffDelegationUse,
    tenant_id: Option<String>,
    roles: Vec<String>,
    resources: StaffResources,
    perm_v: u64,
    jti: String,
    iat: u64,
    exp: u64,
}

/// Fresh IAM data must populate this value; callers must not copy scope from
/// request headers. A signed identity alone never grants a resource permission.
#[derive(Clone)]
pub struct StaffSessionIdentity {
    pub sub: String,
    pub tenant_id: Option<String>,
    pub roles: Vec<String>,
    pub resources: StaffResources,
    pub perm_v: u64,
    pub must_change_password: bool,
}

impl StaffSessionIdentity {
    pub fn validate(&self) -> Result<(), StaffSessionError> {
        if !identifier(&self.sub)
            || self.tenant_id.as_deref().is_some_and(|id| !decimal_id(id))
            || self.roles.len() > 128
            || self.roles.iter().any(|role| !identifier(role))
            || self.roles.iter().collect::<HashSet<_>>().len() != self.roles.len()
        {
            return Err(StaffSessionError::InvalidIdentity);
        }
        if self.must_change_password {
            return match &self.resources {
                StaffResources::List(resources)
                    if resources.is_empty() && self.roles.is_empty() =>
                {
                    Ok(())
                }
                _ => Err(StaffSessionError::InvalidIdentity),
            };
        }
        match &self.resources {
            StaffResources::All(_) if self.tenant_id.is_none() => Ok(()),
            StaffResources::List(resources)
                if self.tenant_id.is_some()
                    && resources.len() <= 64
                    && resources.iter().all(|app| application_id(app))
                    && resources.iter().collect::<HashSet<_>>().len() == resources.len() =>
            {
                Ok(())
            }
            _ => Err(StaffSessionError::InvalidIdentity),
        }
    }
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_:-".contains(&c))
}

fn decimal_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 20
        && !value.starts_with('0')
        && value.bytes().all(|c| c.is_ascii_digit())
        && value.parse::<u64>().is_ok()
}

/// Application ids follow the platform directory (`flare_applications.app_id`): 1-32 characters
/// of `[0-9A-Za-z_-]`, which includes the default application "0". Tenants keep canonical
/// decimal ids.
fn application_id(value: &str) -> bool {
    !value.is_empty()
        && value != "default"
        && value.len() <= 32
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

fn valid_kid(value: &str) -> bool {
    value.strip_prefix("iam-").is_some_and(decimal_id)
}

fn uuid_v4(value: &str) -> bool {
    uuid::Uuid::parse_str(value)
        .is_ok_and(|id| id.get_version_num() == 4 && id.to_string() == value)
}

pub fn canonical_csrf_nonce(value: &str) -> bool {
    value.len() == 43
        && URL_SAFE_NO_PAD
            .decode(value)
            .is_ok_and(|bytes| bytes.len() == 32 && URL_SAFE_NO_PAD.encode(bytes) == value)
}

fn required_nullable_tenant<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}

/// Deliberately not Debug: the bound CSRF nonce is not diagnostic material.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaffSessionClaims {
    pub iss: String,
    pub aud: String,
    pub sub: String,
    pub kind: StaffKind,
    pub token_use: StaffSessionUse,
    #[serde(deserialize_with = "required_nullable_tenant")]
    pub tenant_id: Option<String>,
    pub roles: Vec<String>,
    pub resources: StaffResources,
    pub perm_v: u64,
    pub sid: String,
    pub jti: String,
    pub iat: u64,
    pub exp: u64,
    pub must_change_password: bool,
    pub csrf: String,
}

impl StaffSessionClaims {
    fn validate_at(&self, now: u64) -> Result<(), StaffSessionError> {
        if self.iss != STAFF_ISSUER
            || self.aud != STAFF_AUDIENCE
            || self.iat == 0
            || !self
                .exp
                .checked_sub(self.iat)
                .is_some_and(|ttl| ttl > 0 && ttl <= STAFF_ACCESS_TTL_SECONDS)
            || !uuid_v4(&self.sid)
            || !uuid_v4(&self.jti)
            || !canonical_csrf_nonce(&self.csrf)
        {
            return Err(StaffSessionError::InvalidClaims);
        }
        StaffSessionIdentity {
            sub: self.sub.clone(),
            tenant_id: self.tenant_id.clone(),
            roles: self.roles.clone(),
            resources: self.resources.clone(),
            perm_v: self.perm_v,
            must_change_password: self.must_change_password,
        }
        .validate()?;
        if now < self.iat {
            return Err(StaffSessionError::NotYetValid);
        }
        if now >= self.exp {
            return Err(StaffSessionError::Expired);
        }
        Ok(())
    }
}

/// Immutable proof of signature, closed header, claims, and time validation at
/// the verifier's supplied clock. This does not prove current revocation or
/// resource authorization, and must not be cached as either.
///
/// Untrusted JSON cannot be deserialized as a verification proof:
/// ```compile_fail
/// use flare_admin_iam::domain::aggregate::staff_session::VerifiedStaffSession;
/// let _: VerifiedStaffSession = serde_json::from_str("{}").unwrap();
/// ```
/// The verified claims cannot be changed in place:
/// ```compile_fail
/// use flare_admin_iam::domain::aggregate::staff_session::VerifiedStaffSession;
/// fn change_nonce(session: &mut VerifiedStaffSession) {
///     session.as_claims().csrf.clear();
/// }
/// ```
#[derive(Clone)]
pub struct VerifiedStaffSession {
    claims: StaffSessionClaims,
}

impl VerifiedStaffSession {
    /// Read-only decoded data. Cloning it creates only an unverified DTO, not a
    /// new verification proof. Permission and revocation checks remain separate.
    pub fn as_claims(&self) -> &StaffSessionClaims {
        &self.claims
    }
}

pub struct StaffSessionSigner {
    signer: EdDsaSigner,
    #[cfg(test)]
    key: jsonwebtoken::EncodingKey,
}

impl StaffSessionSigner {
    pub fn from_ed25519_pem(kid: &str, private_pem: &[u8]) -> Result<Self, StaffSessionError> {
        if !valid_kid(kid) {
            return Err(StaffSessionError::InvalidKey);
        }
        Ok(Self {
            signer: EdDsaSigner::from_pem(kid, private_pem)?,
            #[cfg(test)]
            key: jsonwebtoken::EncodingKey::from_ed_pem(private_pem)
                .map_err(|_| StaffSessionError::InvalidKey)?,
        })
    }

    /// Clock and cryptographically random sid/jti/nonce are supplied by IAM.
    /// No grace refresh method is exposed on this access-token signer.
    pub fn issue_at(
        &self,
        identity: StaffSessionIdentity,
        sid: &str,
        jti: &str,
        csrf: &str,
        now: u64,
    ) -> Result<String, StaffSessionError> {
        self.issue_in_window(identity, sid, jti, csrf, StaffAccessWindow::new(now, None)?)
    }

    /// IAM may shorten, never extend, access validity to the earliest active
    /// binding deadline. Deadlines are UTC seconds rounded DOWN from storage.
    /// A role expiring in the current second cannot authorize another token.
    pub fn issue_in_window(
        &self,
        identity: StaffSessionIdentity,
        sid: &str,
        jti: &str,
        csrf: &str,
        window: StaffAccessWindow,
    ) -> Result<String, StaffSessionError> {
        identity.validate()?;
        let now = window.issued_at;
        let claims = StaffSessionClaims {
            iss: STAFF_ISSUER.into(),
            aud: STAFF_AUDIENCE.into(),
            sub: identity.sub,
            kind: StaffKind::Staff,
            token_use: StaffSessionUse::Session,
            tenant_id: identity.tenant_id,
            roles: identity.roles,
            resources: identity.resources,
            perm_v: identity.perm_v,
            sid: sid.into(),
            jti: jti.into(),
            iat: now,
            exp: window.expires_at,
            must_change_password: identity.must_change_password,
            csrf: csrf.into(),
        };
        claims.validate_at(now)?;
        Ok(self.signer.sign(&claims, MAX_STAFF_ACCESS_TOKEN_BYTES)?)
    }
}

impl StaffSessionSigner {
    /// A pending password change grants nothing, so it is never delegated.
    pub fn issue_delegation(
        &self,
        identity: StaffSessionIdentity,
        jti: &str,
        now: u64,
    ) -> Result<String, StaffSessionError> {
        identity.validate()?;
        if identity.must_change_password || now == 0 || !uuid_v4(jti) {
            return Err(StaffSessionError::InvalidIdentity);
        }
        let claims = StaffDelegationClaims {
            iss: STAFF_ISSUER,
            aud: STAFF_AUDIENCE,
            sub: identity.sub,
            kind: StaffKind::Staff,
            token_use: StaffDelegationUse::Delegation,
            tenant_id: identity.tenant_id,
            roles: identity.roles,
            resources: identity.resources,
            perm_v: identity.perm_v,
            jti: jti.into(),
            iat: now,
            exp: now
                .checked_add(STAFF_DELEGATION_TTL_SECONDS)
                .ok_or(StaffSessionError::InvalidClaims)?,
        };
        Ok(self.signer.sign(&claims, MAX_STAFF_ACCESS_TOKEN_BYTES)?)
    }
}

/// Public-only, bounded IAM key ring. No remote JOSE key lookup or default kid.
pub struct StaffSessionVerifier {
    ring: EdDsaKeyRing,
}

impl StaffSessionVerifier {
    pub fn from_ed25519_pem(kid: &str, public_pem: &[u8]) -> Result<Self, StaffSessionError> {
        if !valid_kid(kid) {
            return Err(StaffSessionError::InvalidKey);
        }
        Ok(Self {
            ring: EdDsaKeyRing::from_pem(kid, public_pem)?,
        })
    }

    pub fn from_jwks(value: &serde_json::Value) -> Result<Self, StaffSessionError> {
        Ok(Self {
            ring: EdDsaKeyRing::from_jwks(value, valid_kid)?,
        })
    }

    pub fn fingerprints(&self) -> &BTreeMap<String, String> {
        self.ring.fingerprints()
    }

    pub fn verify_at(
        &self,
        token: &str,
        now: u64,
    ) -> Result<VerifiedStaffSession, StaffSessionError> {
        let claims: StaffSessionClaims = self.ring.verify(
            token,
            MAX_STAFF_ACCESS_TOKEN_BYTES,
            STAFF_ISSUER,
            STAFF_AUDIENCE,
        )?;
        claims.validate_at(now)?;
        Ok(VerifiedStaffSession { claims })
    }
}

pub struct NewRefreshSession {
    pub sid: String,
    pub user_id: String,
    pub refresh_hash: String,
    pub csrf_nonce: String,
    pub access_jti: String,
    pub access_expires_at_ms: i64,
    pub now_ms: i64,
}

/// A refresh family found by the presented nonce, with the employee behind it re-read from
/// IAM (active employee, active tenant). The lifetime is restored, not trusted from the row.
pub struct RefreshRecord {
    pub sid: String,
    pub csrf_nonce: String,
    pub access_jti: String,
    pub access_expires_at_ms: i64,
    pub lifetime: RefreshLifetime,
    pub actor: Actor,
}

pub struct Rotation<'a> {
    pub record: &'a RefreshRecord,
    pub presented_hash: &'a str,
    pub next: RefreshLifetime,
    pub refresh_hash: String,
    pub access_jti: String,
    pub access_expires_at_ms: i64,
}

#[derive(Clone, Debug)]
pub struct PersonalToken {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub last_used_at: Option<i64>,
    pub revoked_at: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{
        Signer, SigningKey,
        pkcs8::{EncodePrivateKey, EncodePublicKey},
    };
    use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
    use rand_core::{OsRng, RngCore};
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn key_ring_rotation_accepts_overlap_and_rejects_retired_unknown_and_private_keys() {
        let old = SigningKey::generate(&mut OsRng);
        let new = SigningKey::generate(&mut OsRng);
        let jwk = |kid: &str, key: &SigningKey| json!({"kid":kid,"kty":"OKP","crv":"Ed25519","alg":"EdDSA","use":"sig","x":URL_SAFE_NO_PAD.encode(key.verifying_key().as_bytes())});
        let a = jwk("iam-1", &old);
        let b = jwk("iam-2", &new);
        let old_signer = StaffSessionSigner::from_ed25519_pem(
            "iam-1",
            old.to_pkcs8_pem(Default::default()).unwrap().as_bytes(),
        )
        .unwrap();
        let new_signer = StaffSessionSigner::from_ed25519_pem(
            "iam-2",
            new.to_pkcs8_pem(Default::default()).unwrap().as_bytes(),
        )
        .unwrap();
        let old_token = issue(&old_signer, identity());
        let new_token = issue(&new_signer, identity());
        let overlap = StaffSessionVerifier::from_jwks(&json!({"keys":[a,b]})).unwrap();
        assert_eq!(overlap.fingerprints().len(), 2);
        assert_eq!(
            overlap.fingerprints()["iam-1"],
            format!("{:x}", Sha256::digest(old.verifying_key().as_bytes()))
        );
        assert!(overlap.verify_at(&old_token, NOW).is_ok());
        assert!(overlap.verify_at(&new_token, NOW).is_ok());
        let retired = StaffSessionVerifier::from_jwks(&json!({"keys":[b]})).unwrap();
        assert_eq!(
            retired.fingerprints().keys().collect::<Vec<_>>(),
            vec!["iam-2"]
        );
        assert!(retired.verify_at(&old_token, NOW).is_err());
        assert!(retired.verify_at(&new_token, NOW).is_ok());
        let mut private = a.clone();
        private["d"] = json!("never-accept-a-private-jwk");
        let mut alias = a.clone();
        alias["kid"] = json!("iam-3");
        let mut remote = a.clone();
        remote["jku"] = json!("https://invalid.example/keys");
        for ring in [
            json!({"keys":[]}),
            json!({"keys":[private]}),
            json!({"keys":[a,a]}),
            json!({"keys":[a,alias]}),
            json!({"keys":[remote]}),
            json!({"keys":[a],"url":"remote"}),
        ] {
            assert!(StaffSessionVerifier::from_jwks(&ring).is_err());
        }
    }

    fn setup() -> (StaffSessionSigner, StaffSessionVerifier) {
        // Runtime-only random keys, never fixed PEM or filesystem material.
        let key = SigningKey::generate(&mut OsRng);
        let private = key.to_pkcs8_pem(Default::default()).unwrap();
        let public = key
            .verifying_key()
            .to_public_key_pem(Default::default())
            .unwrap();
        (
            StaffSessionSigner::from_ed25519_pem("iam-1", private.as_bytes()).unwrap(),
            StaffSessionVerifier::from_ed25519_pem("iam-1", public.as_bytes()).unwrap(),
        )
    }
    fn identity() -> StaffSessionIdentity {
        StaffSessionIdentity {
            sub: "101".into(),
            tenant_id: Some("202".into()),
            roles: vec!["im_admin".into()],
            resources: StaffResources::List(vec!["303".into()]),
            perm_v: 7,
            must_change_password: false,
        }
    }
    fn issue(signer: &StaffSessionSigner, identity: StaffSessionIdentity) -> String {
        let mut nonce = [0_u8; 32];
        OsRng.fill_bytes(&mut nonce);
        signer
            .issue_at(
                identity,
                &uuid::Uuid::new_v4().to_string(),
                &uuid::Uuid::new_v4().to_string(),
                &URL_SAFE_NO_PAD.encode(nonce),
                NOW,
            )
            .unwrap()
    }
    fn claims(signer: &StaffSessionSigner) -> Value {
        let raw = issue(signer, identity());
        serde_json::from_slice(
            &URL_SAFE_NO_PAD
                .decode(raw.split('.').nth(1).unwrap())
                .unwrap(),
        )
        .unwrap()
    }
    fn signed(signer: &StaffSessionSigner, value: &Value) -> String {
        let mut header = Header::new(Algorithm::EdDSA);
        header.kid = Some("iam-1".into());
        encode(&header, value, &signer.key).unwrap()
    }

    fn raw_signed(key: &SigningKey, header: &str, claims: &Value) -> String {
        raw_signed_json(key, header, &serde_json::to_string(claims).unwrap())
    }

    fn raw_signed_json(key: &SigningKey, header: &str, claims: &str) -> String {
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.as_bytes()),
            URL_SAFE_NO_PAD.encode(claims.as_bytes())
        );
        let signature = key.sign(input.as_bytes());
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
    }

    #[test]
    fn staff_session_rejects_unknown_critical_and_duplicate_protected_headers() {
        let (s, _) = setup();
        let claims = claims(&s);
        let key = SigningKey::generate(&mut OsRng);
        let public = key
            .verifying_key()
            .to_public_key_pem(Default::default())
            .unwrap();
        let v = StaffSessionVerifier::from_ed25519_pem("iam-1", public.as_bytes()).unwrap();
        let good = r#"{"alg":"EdDSA","typ":"JWT","kid":"iam-1"}"#;
        assert!(v.verify_at(&raw_signed(&key, good, &claims), NOW).is_ok());
        for protected in [
            r#"{"alg":"EdDSA","typ":"JWT","kid":"iam-1","crit":["unsupported"],"unsupported":true}"#,
            r#"{"alg":"EdDSA","typ":"JWT","kid":"iam-1","b64":false}"#,
            r#"{"alg":"EdDSA","typ":"JWT","kid":"iam-1","crit":[]}"#,
            r#"{"alg":"EdDSA","typ":"JWT","kid":"iam-1","kid":"iam-1"}"#,
            r#"{"alg":"EdDSA","typ":"JWT","kid":"iam-1","alg":"EdDSA"}"#,
            r#"{"alg":"EdDSA","typ":"JWT","typ":"JWT","kid":"iam-1"}"#,
        ] {
            assert!(matches!(
                v.verify_at(&raw_signed(&key, protected, &claims), NOW),
                Err(StaffSessionError::InvalidHeader)
            ));
        }
    }

    #[test]
    fn staff_session_rejects_raw_signed_duplicate_claims() {
        let (s, _) = setup();
        let claims = claims(&s);
        let key = SigningKey::generate(&mut OsRng);
        let public = key
            .verifying_key()
            .to_public_key_pem(Default::default())
            .unwrap();
        let v = StaffSessionVerifier::from_ed25519_pem("iam-1", public.as_bytes()).unwrap();
        let header = r#"{"alg":"EdDSA","typ":"JWT","kid":"iam-1"}"#;
        let original = serde_json::to_string(&claims).unwrap();
        assert!(
            v.verify_at(&raw_signed_json(&key, header, &original), NOW)
                .is_ok()
        );
        for field in [
            "sub",
            "iss",
            "aud",
            "tenant_id",
            "roles",
            "resources",
            "perm_v",
            "iat",
            "exp",
            "csrf",
            "sid",
            "jti",
            "kind",
            "token_use",
            "must_change_password",
        ] {
            // Sign literal duplicate JSON; Value would silently deduplicate it.
            let mut duplicated = original.clone();
            assert_eq!(duplicated.pop(), Some('}'));
            duplicated.push(',');
            duplicated.push_str(&serde_json::to_string(field).unwrap());
            duplicated.push(':');
            duplicated.push_str(&serde_json::to_string(&claims[field]).unwrap());
            duplicated.push('}');
            assert!(
                v.verify_at(&raw_signed_json(&key, header, &duplicated), NOW)
                    .is_err(),
                "duplicate {field}"
            );
        }
    }

    #[test]
    fn staff_session_rejects_valid_public_private_key_swaps() {
        let key = SigningKey::generate(&mut OsRng);
        let private = key.to_pkcs8_pem(Default::default()).unwrap();
        let public = key
            .verifying_key()
            .to_public_key_pem(Default::default())
            .unwrap();
        assert!(StaffSessionSigner::from_ed25519_pem("iam-1", private.as_bytes()).is_ok());
        assert!(StaffSessionVerifier::from_ed25519_pem("iam-1", public.as_bytes()).is_ok());
        assert!(StaffSessionSigner::from_ed25519_pem("iam-1", public.as_bytes()).is_err());
        assert!(StaffSessionVerifier::from_ed25519_pem("iam-1", private.as_bytes()).is_err());
    }

    #[test]
    fn delegation_is_short_lived_unbound_and_never_a_session() {
        let (s, v) = setup();
        let jti = uuid::Uuid::new_v4().to_string();
        let token = s.issue_delegation(identity(), &jti, NOW).unwrap();
        let claims: Value = serde_json::from_slice(
            &URL_SAFE_NO_PAD
                .decode(token.split('.').nth(1).unwrap())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(claims["token_use"], "delegation");
        assert_eq!(
            claims["exp"].as_u64().unwrap() - NOW,
            STAFF_DELEGATION_TTL_SECONDS
        );
        assert_eq!(claims["jti"], jti.as_str());
        for bound in ["sid", "csrf", "must_change_password"] {
            assert!(claims.get(bound).is_none(), "{bound}");
        }
        assert!(v.verify_at(&token, NOW).is_err());
        let pending = StaffSessionIdentity {
            roles: Vec::new(),
            resources: StaffResources::List(Vec::new()),
            must_change_password: true,
            ..identity()
        };
        assert!(s.issue_delegation(pending, &jti, NOW).is_err());
        assert!(s.issue_delegation(identity(), "not-a-uuid", NOW).is_err());
    }

    #[test]
    fn staff_session_roundtrip_tenant_and_platform() {
        let (s, v) = setup();
        let c = v.verify_at(&issue(&s, identity()), NOW).unwrap();
        assert_eq!(c.as_claims().tenant_id.as_deref(), Some("202"));
        assert_eq!(c.as_claims().perm_v, 7);
        assert_eq!(c.as_claims().exp - c.as_claims().iat, 900);
        let p = StaffSessionIdentity {
            tenant_id: None,
            resources: StaffResources::All(AllResources::All),
            ..identity()
        };
        let c = v.verify_at(&issue(&s, p), NOW + 899).unwrap();
        assert!(c.as_claims().tenant_id.is_none());
        assert_eq!(
            c.as_claims().resources,
            StaffResources::All(AllResources::All)
        );
    }
    #[test]
    fn staff_session_deadline_can_only_shorten_positive_access_validity() {
        let (s, v) = setup();
        let original = claims(&s);
        let sid = original["sid"].as_str().unwrap();
        let jti = original["jti"].as_str().unwrap();
        let csrf = original["csrf"].as_str().unwrap();
        for deadline in [None, Some(NOW + 900), Some(NOW + 901), Some(u64::MAX)] {
            let token = s
                .issue_in_window(
                    identity(),
                    sid,
                    jti,
                    csrf,
                    StaffAccessWindow::new(NOW, deadline).unwrap(),
                )
                .unwrap();
            assert_eq!(v.verify_at(&token, NOW).unwrap().as_claims().exp, NOW + 900);
        }
        let token = s
            .issue_in_window(
                identity(),
                sid,
                jti,
                csrf,
                StaffAccessWindow::new(NOW, Some(NOW + 1)).unwrap(),
            )
            .unwrap();
        assert_eq!(v.verify_at(&token, NOW).unwrap().as_claims().exp, NOW + 1);
        assert!(matches!(
            v.verify_at(&token, NOW + 1),
            Err(StaffSessionError::Expired)
        ));
        for deadline in [0, NOW - 1, NOW] {
            assert!(StaffAccessWindow::new(NOW, Some(deadline)).is_err());
        }
        assert!(StaffAccessWindow::new(u64::MAX, None).is_err());
        assert!(StaffAccessWindow::new(0, None).is_err());
    }
    #[test]
    fn staff_session_bootstrap_scope_is_empty() {
        let (s, v) = setup();
        for tenant_id in [None, Some("202".into())] {
            let i = StaffSessionIdentity {
                tenant_id,
                roles: vec![],
                resources: StaffResources::List(vec![]),
                must_change_password: true,
                ..identity()
            };
            assert!(
                v.verify_at(&issue(&s, i), NOW)
                    .unwrap()
                    .as_claims()
                    .must_change_password
            );
        }
        let i = StaffSessionIdentity {
            must_change_password: true,
            ..identity()
        };
        assert!(i.validate().is_err());
    }
    #[test]
    fn staff_session_rejects_hs256_and_unsigned() {
        let (s, v) = setup();
        let raw = encode(
            &Header::new(Algorithm::HS256),
            &claims(&s),
            &EncodingKey::from_secret(b"fixture-only-secret"),
        )
        .unwrap();
        assert!(v.verify_at(&raw, NOW).is_err());
        let token = issue(&s, identity());
        assert!(
            v.verify_at(&format!("{}.", token.rsplit_once('.').unwrap().0), NOW)
                .is_err()
        );
    }
    #[test]
    fn staff_session_rejects_wrong_public_key() {
        let (s, _) = setup();
        let (_, other) = setup();
        assert!(other.verify_at(&issue(&s, identity()), NOW).is_err());
    }
    #[test]
    fn staff_session_rejects_wrong_or_missing_kid() {
        let (s, v) = setup();
        for kid in [None, Some("iam-2".into()), Some("gateway".into())] {
            let mut h = Header::new(Algorithm::EdDSA);
            h.kid = kid;
            assert!(
                v.verify_at(&encode(&h, &claims(&s), &s.key).unwrap(), NOW)
                    .is_err()
            );
        }
    }
    #[test]
    fn staff_session_rejects_key_urls_and_content_type() {
        let (s, v) = setup();
        for field in ["jku", "x5u", "cty"] {
            let mut h = serde_json::to_value(Header::new(Algorithm::EdDSA)).unwrap();
            h["kid"] = json!("iam-1");
            h[field] = json!("https://invalid.example/key");
            let h: Header = serde_json::from_value(h).unwrap();
            assert!(
                v.verify_at(&encode(&h, &claims(&s), &s.key).unwrap(), NOW)
                    .is_err()
            );
        }
    }
    #[test]
    fn staff_session_rejects_expired_and_future_issue() {
        let (s, v) = setup();
        let token = issue(&s, identity());
        assert!(matches!(
            v.verify_at(&token, NOW - 1),
            Err(StaffSessionError::NotYetValid)
        ));
        assert!(matches!(
            v.verify_at(&token, NOW + 900),
            Err(StaffSessionError::Expired)
        ));
    }
    #[test]
    fn staff_session_requires_positive_bounded_ttl() {
        let (s, v) = setup();
        for ttl in [1, 899, 900] {
            let mut c = claims(&s);
            c["exp"] = json!(NOW + ttl);
            assert!(v.verify_at(&signed(&s, &c), NOW).is_ok());
        }
        for ttl in [0, 901, 3600] {
            let mut c = claims(&s);
            c["exp"] = json!(NOW + ttl);
            assert!(v.verify_at(&signed(&s, &c), NOW).is_err());
        }
        let mut c = claims(&s);
        c["iat"] = json!(u64::MAX);
        c["exp"] = json!(u64::MAX);
        assert!(v.verify_at(&signed(&s, &c), NOW).is_err());
    }
    #[test]
    fn staff_session_rejects_other_token_family() {
        let (s, v) = setup();
        for (field, value) in [
            ("kind", "user"),
            ("kind", "service"),
            ("token_use", "pat"),
            ("token_use", "projection"),
            ("token_use", "refresh"),
        ] {
            let mut c = claims(&s);
            c[field] = json!(value);
            assert!(v.verify_at(&signed(&s, &c), NOW).is_err());
        }
    }
    #[test]
    fn staff_session_rejects_wrong_issuer_audience() {
        let (s, v) = setup();
        for (field, value) in [
            ("iss", "flare-im-console"),
            ("aud", "flare-internal"),
            ("aud", "flare-core-projection"),
        ] {
            let mut c = claims(&s);
            c[field] = json!(value);
            assert!(v.verify_at(&signed(&s, &c), NOW).is_err());
        }
    }
    #[test]
    fn staff_session_rejects_duplicate_or_bad_roles() {
        for roles in [
            vec!["admin".into(), "admin".into()],
            vec![" admin".into()],
            vec!["".into()],
            vec!["*".into()],
            (0..129).map(|n| format!("role{n}")).collect(),
        ] {
            assert!(
                StaffSessionIdentity {
                    roles,
                    ..identity()
                }
                .validate()
                .is_err()
            );
        }
    }
    #[test]
    fn staff_session_rejects_bad_scope_combinations() {
        assert!(
            StaffSessionIdentity {
                resources: StaffResources::All(AllResources::All),
                ..identity()
            }
            .validate()
            .is_err()
        );
        assert!(
            StaffSessionIdentity {
                tenant_id: None,
                ..identity()
            }
            .validate()
            .is_err()
        );
        assert!(
            StaffSessionIdentity {
                roles: vec![],
                resources: StaffResources::List(vec![]),
                ..identity()
            }
            .validate()
            .is_ok()
        );
        assert!(
            StaffSessionIdentity {
                resources: StaffResources::List(vec!["303".into(), "303".into()]),
                ..identity()
            }
            .validate()
            .is_err()
        );
    }
    #[test]
    fn staff_session_validates_directory_apps_and_canonical_tenant_ids() {
        let long = "x".repeat(33);
        for id in ["", "default", " 12", "1.0", "*", "a b", long.as_str()] {
            assert!(
                StaffSessionIdentity {
                    resources: StaffResources::List(vec![id.into()]),
                    ..identity()
                }
                .validate()
                .is_err(),
                "app {id:?}"
            );
        }
        // Directory ids such as the default application "0" are valid application ids.
        for id in ["0", "01", "-1", "app_1", "18446744073709551616"] {
            assert!(
                StaffSessionIdentity {
                    resources: StaffResources::List(vec![id.into()]),
                    ..identity()
                }
                .validate()
                .is_ok(),
                "app {id:?}"
            );
        }
        for id in [
            "",
            "0",
            "01",
            " 12",
            "-1",
            "1.0",
            "*",
            "18446744073709551616",
        ] {
            assert!(
                StaffSessionIdentity {
                    tenant_id: Some(id.into()),
                    ..identity()
                }
                .validate()
                .is_err(),
                "tenant {id:?}"
            );
        }
        assert!(
            StaffSessionIdentity {
                resources: StaffResources::List((1..=65).map(|n| n.to_string()).collect()),
                ..identity()
            }
            .validate()
            .is_err()
        );
    }
    #[test]
    fn staff_session_caps_fields_and_token() {
        let (s, v) = setup();
        assert!(
            StaffSessionIdentity {
                sub: "a".repeat(129),
                ..identity()
            }
            .validate()
            .is_err()
        );
        let large = StaffSessionIdentity {
            roles: (0..128)
                .map(|n| format!("role{n}{}", "a".repeat(115)))
                .collect(),
            ..identity()
        };
        assert!(matches!(
            s.issue_at(
                large,
                &uuid::Uuid::new_v4().to_string(),
                &uuid::Uuid::new_v4().to_string(),
                &URL_SAFE_NO_PAD.encode([7; 32]),
                NOW
            ),
            Err(StaffSessionError::TooLarge)
        ));
        assert!(
            v.verify_at(&"a".repeat(MAX_STAFF_ACCESS_TOKEN_BYTES + 1), NOW)
                .is_err()
        );
    }
    #[test]
    fn staff_session_rejects_unknown_and_missing_claims() {
        let (s, v) = setup();
        let mut c = claims(&s);
        c["unknown"] = json!("999");
        assert!(v.verify_at(&signed(&s, &c), NOW).is_err());
        for field in [
            "tenant_id",
            "jti",
            "csrf",
            "must_change_password",
            "token_use",
            "perm_v",
            "roles",
        ] {
            let mut c = claims(&s);
            c.as_object_mut().unwrap().remove(field);
            assert!(
                v.verify_at(&signed(&s, &c), NOW).is_err(),
                "missing {field}"
            );
        }
    }
    #[test]
    fn staff_session_requires_canonical_v4_ids() {
        let (s, v) = setup();
        for id in [
            "",
            "00000000-0000-0000-0000-000000000000",
            "101",
            "urn:uuid:550e8400-e29b-41d4-a716-446655440000",
            "550E8400-E29B-41D4-A716-446655440000",
        ] {
            for field in ["sid", "jti"] {
                let mut c = claims(&s);
                c[field] = json!(id);
                assert!(v.verify_at(&signed(&s, &c), NOW).is_err());
            }
        }
    }
    #[test]
    fn staff_session_requires_canonical_nonce() {
        let valid = URL_SAFE_NO_PAD.encode([255; 32]);
        assert!(canonical_csrf_nonce(&valid));
        for nonce in [
            String::new(),
            format!("{valid}="),
            URL_SAFE_NO_PAD.encode([7; 31]),
            "x".repeat(43),
            format!("{}!", &valid[..42]),
        ] {
            assert!(!canonical_csrf_nonce(&nonce));
        }
    }
    #[test]
    fn staff_session_constructor_rejects_bad_key_and_kid() {
        for kid in ["iam-0", "iam-01", "gateway", "iam--1", "iam-1\n"] {
            assert!(StaffSessionSigner::from_ed25519_pem(kid, b"invalid").is_err());
            assert!(StaffSessionVerifier::from_ed25519_pem(kid, b"invalid").is_err());
        }
        assert!(StaffSessionSigner::from_ed25519_pem("iam-1", b"invalid").is_err());
        assert!(StaffSessionVerifier::from_ed25519_pem("iam-1", b"invalid").is_err());
    }
    #[test]
    fn staff_session_rejects_malformed_token() {
        let (_, v) = setup();
        for raw in ["", "a", "a.b.c", "a.b.c.d", "Bearer eyJ", "a.\nb.c"] {
            assert!(v.verify_at(raw, NOW).is_err());
        }
    }
    #[test]
    fn staff_session_zero_perm_version_is_not_rewritten() {
        let (s, v) = setup();
        let i = StaffSessionIdentity {
            perm_v: 0,
            roles: vec![],
            resources: StaffResources::List(vec![]),
            ..identity()
        };
        let c = v.verify_at(&issue(&s, i), NOW).unwrap();
        assert_eq!(c.as_claims().perm_v, 0);
        assert!(c.as_claims().roles.is_empty());
        assert_eq!(c.as_claims().resources, StaffResources::List(vec![]));
    }
}
