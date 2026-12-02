//! EdDSA (Ed25519) JWT primitives: a signer holding one private key under its kid, and a
//! public-only, bounded key ring. Claims, issuer, audience, lifetimes and the kid naming rule
//! belong to the issuing context; this module only signs, parses the closed protected header and
//! verifies the signature, issuer and audience.
use std::collections::{BTreeMap, HashSet};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

/// Keys a ring holds at most, covering the rotation overlap.
pub const MAX_RING_KEYS: usize = 8;
const MAX_PROTECTED_HEADER_BYTES: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JwtError {
    InvalidKey,
    InvalidHeader,
    InvalidToken,
    TooLarge,
}

pub struct EdDsaSigner {
    kid: String,
    key: EncodingKey,
}

impl EdDsaSigner {
    /// `kid` is already checked against the issuer's naming rule.
    pub fn from_pem(kid: &str, private_pem: &[u8]) -> Result<Self, JwtError> {
        let key = EncodingKey::from_ed_pem(private_pem).map_err(|_| JwtError::InvalidKey)?;
        Ok(Self {
            kid: kid.to_owned(),
            key,
        })
    }

    pub fn sign(&self, claims: &impl Serialize, max_bytes: usize) -> Result<String, JwtError> {
        let mut header = Header::new(Algorithm::EdDSA);
        header.kid = Some(self.kid.clone());
        let token = encode(&header, claims, &self.key).map_err(|_| JwtError::InvalidKey)?;
        if token.len() > max_bytes {
            return Err(JwtError::TooLarge);
        }
        Ok(token)
    }
}

/// Public-only key ring. No remote JOSE key lookup or default kid.
pub struct EdDsaKeyRing {
    keys: BTreeMap<String, DecodingKey>,
    fingerprints: BTreeMap<String, String>,
}

// jsonwebtoken 9's Header ignores unknown JOSE fields, including crit/b64.
// Only our own closed protected header is accepted, before signature verification.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProtectedHeader {
    alg: Algorithm,
    typ: String,
    kid: String,
}

impl EdDsaKeyRing {
    /// `kid` is already checked against the issuer's naming rule.
    pub fn from_pem(kid: &str, public_pem: &[u8]) -> Result<Self, JwtError> {
        let key = DecodingKey::from_ed_pem(public_pem).map_err(|_| JwtError::InvalidKey)?;
        use ed25519_dalek::pkcs8::DecodePublicKey;
        let public = ed25519_dalek::VerifyingKey::from_public_key_pem(
            std::str::from_utf8(public_pem).map_err(|_| JwtError::InvalidKey)?,
        )
        .map_err(|_| JwtError::InvalidKey)?;
        Ok(Self {
            keys: [(kid.to_owned(), key)].into_iter().collect(),
            fingerprints: [(
                kid.to_owned(),
                format!("{:x}", Sha256::digest(public.as_bytes())),
            )]
            .into_iter()
            .collect(),
        })
    }

    /// A closed `{"keys":[...]}` document of 1..=8 OKP/Ed25519 signing keys with distinct kids
    /// and key material; every kid must pass `valid_kid`.
    pub fn from_jwks(
        value: &serde_json::Value,
        valid_kid: impl Fn(&str) -> bool,
    ) -> Result<Self, JwtError> {
        let invalid = || JwtError::InvalidKey;
        let object = value.as_object().ok_or_else(invalid)?;
        if object.len() != 1 {
            return Err(invalid());
        }
        let entries = object
            .get("keys")
            .and_then(|v| v.as_array())
            .ok_or_else(invalid)?;
        if !(1..=MAX_RING_KEYS).contains(&entries.len()) {
            return Err(invalid());
        }
        let mut keys = BTreeMap::new();
        let mut fingerprints = BTreeMap::new();
        let mut materials = HashSet::new();
        for entry in entries {
            let object = entry.as_object().ok_or_else(invalid)?;
            if object
                .keys()
                .any(|name| !["kty", "crv", "alg", "use", "kid", "x"].contains(&name.as_str()))
            {
                return Err(invalid());
            }
            let field = |name| entry.get(name).and_then(|v| v.as_str());
            let kid = field("kid").ok_or_else(invalid)?;
            let x = field("x").ok_or_else(invalid)?;
            if !valid_kid(kid)
                || field("kty") != Some("OKP")
                || field("crv") != Some("Ed25519")
                || entry
                    .get("alg")
                    .is_some_and(|v| v.as_str() != Some("EdDSA"))
                || entry.get("use").is_some_and(|v| v.as_str() != Some("sig"))
            {
                return Err(invalid());
            }
            let raw = URL_SAFE_NO_PAD.decode(x).map_err(|_| invalid())?;
            let raw: [u8; 32] = raw.try_into().map_err(|_| invalid())?;
            let public = ed25519_dalek::VerifyingKey::from_bytes(&raw).map_err(|_| invalid())?;
            if public.is_weak()
                || URL_SAFE_NO_PAD.encode(raw) != x
                || !materials.insert(x.to_string())
            {
                return Err(invalid());
            }
            let key = DecodingKey::from_ed_components(x).map_err(|_| invalid())?;
            if keys.insert(kid.to_string(), key).is_some() {
                return Err(invalid());
            }
            fingerprints.insert(kid.to_owned(), format!("{:x}", Sha256::digest(raw)));
        }
        Ok(Self { keys, fingerprints })
    }

    /// SHA-256 of each public key, by kid.
    pub fn fingerprints(&self) -> &BTreeMap<String, String> {
        &self.fingerprints
    }

    /// Size bound, closed `{alg:EdDSA,typ:JWT,kid}` header, a kid in the ring, signature, `iss`
    /// and `aud`, and the presence of `sub/iss/aud/iat/exp`. Time is NOT checked here: the
    /// issuer checks `iat`/`exp` against its injected clock.
    pub fn verify<T: DeserializeOwned>(
        &self,
        token: &str,
        max_bytes: usize,
        issuer: &str,
        audience: &str,
    ) -> Result<T, JwtError> {
        if token.is_empty() || token.len() > max_bytes {
            return Err(JwtError::TooLarge);
        }
        let mut parts = token.split('.');
        let protected = parts.next().ok_or(JwtError::InvalidHeader)?;
        if protected.len() > MAX_PROTECTED_HEADER_BYTES
            || parts.next().is_none()
            || parts.next().is_none()
            || parts.next().is_some()
        {
            return Err(JwtError::InvalidHeader);
        }
        let protected = URL_SAFE_NO_PAD
            .decode(protected)
            .map_err(|_| JwtError::InvalidHeader)?;
        let header: ProtectedHeader =
            serde_json::from_slice(&protected).map_err(|_| JwtError::InvalidHeader)?;
        if header.alg != Algorithm::EdDSA || header.typ != "JWT" {
            return Err(JwtError::InvalidHeader);
        }
        let key = self.keys.get(&header.kid).ok_or(JwtError::InvalidHeader)?;
        let mut validation = Validation::new(Algorithm::EdDSA);
        // Deterministic injected wall clock: exp and iat are checked by the issuer.
        validation.validate_exp = false;
        validation.leeway = 0;
        validation.set_issuer(&[issuer]);
        validation.set_audience(&[audience]);
        validation.set_required_spec_claims(&["sub", "iss", "aud", "iat", "exp"]);
        decode::<T>(token, key, &validation)
            .map(|data| data.claims)
            .map_err(|_| JwtError::InvalidToken)
    }
}
