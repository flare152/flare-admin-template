//! One independently configured MFA key. No signing-key fallback or secret Debug.
use crate::domain::aggregate::mfa::{Authenticator, TotpSecret};
use flare_admin_kernel::{Error, Result, crypto::SealingKey};
use zeroize::Zeroizing;

pub struct MfaCipher {
    key: SealingKey,
}
impl MfaCipher {
    pub fn from_base64(raw: &str) -> Result<Self> {
        Ok(Self {
            key: SealingKey::from_base64(raw)?,
        })
    }
    pub fn matches_key(&self, other: &[u8; 32]) -> bool {
        self.key.matches_key(other)
    }
    pub(crate) fn sealing_key(&self) -> &SealingKey {
        &self.key
    }
    fn aad(user: &str, credential: &str) -> Result<Vec<u8>> {
        if user.is_empty() || user.len() > 128 || uuid::Uuid::parse_str(credential).is_err() {
            return Err(Error::Unavailable);
        }
        Ok(format!("flare-platform/staff-mfa/v1\0{user}\0{credential}").into_bytes())
    }
    pub fn seal(&self, user: &str, credential: &str, secret: &TotpSecret) -> Result<Vec<u8>> {
        let aad = Self::aad(user, credential)?;
        secret.with_seed(|bytes| self.key.seal(&aad, bytes))
    }
    pub fn open(
        &self,
        user: &str,
        credential: &str,
        value: &[u8],
        authenticator: Authenticator,
    ) -> Result<TotpSecret> {
        if value.len() != 61 || value[0] != 1 {
            return Err(Error::Unavailable);
        }
        let aad = Self::aad(user, credential)?;
        let bytes = self.key.open(&aad, value)?;
        if bytes.len() != 32 {
            return Err(Error::Unavailable);
        }
        let mut seed = Zeroizing::new([0; 32]);
        seed.copy_from_slice(&bytes);
        Ok(TotpSecret::from_bytes(seed, authenticator))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    #[test]
    fn encrypted_seed_is_random_and_bound_to_owner_credential_and_key() {
        let a = MfaCipher::from_base64(&STANDARD.encode([17; 32])).unwrap();
        let b = MfaCipher::from_base64(&STANDARD.encode([18; 32])).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let secret = TotpSecret::from_bytes(
            Zeroizing::new(*b"12345678901234567890123456789012"),
            Authenticator::Flare,
        );
        let sealed = a.seal("101", &id, &secret).unwrap();
        assert_ne!(sealed, a.seal("101", &id, &secret).unwrap());
        assert_eq!(
            a.open("101", &id, &sealed, Authenticator::Flare)
                .unwrap()
                .verify("119246", 59_000, None)
                .unwrap(),
            Some(1)
        );
        assert!(a.open("102", &id, &sealed, Authenticator::Flare).is_err());
        assert!(
            a.open(
                "101",
                &uuid::Uuid::new_v4().to_string(),
                &sealed,
                Authenticator::Flare
            )
            .is_err()
        );
        assert!(b.open("101", &id, &sealed, Authenticator::Flare).is_err());
        for index in [0, 1, 13, 60] {
            let mut bad = sealed.clone();
            bad[index] ^= 1;
            assert!(a.open("101", &id, &bad, Authenticator::Flare).is_err());
        }
        assert!(MfaCipher::from_base64(&STANDARD.encode([0; 32])).is_err());
        assert!(MfaCipher::from_base64("bad").is_err());
    }
}
