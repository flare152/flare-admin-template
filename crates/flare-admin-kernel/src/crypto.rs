//! AES-256-GCM sealing under one independently configured key. Each use binds its own
//! associated data, so a ciphertext opens only for the identity it was sealed to. No key
//! fallback, no Debug.
use crate::{Error, Result};
use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use rand_core::{OsRng, RngCore};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

/// Version byte, nonce and tag around the ciphertext.
pub const SEALED_OVERHEAD: usize = 1 + 12 + 16;
const VERSION: u8 = 1;

pub struct SealingKey {
    key: Zeroizing<[u8; 32]>,
}

impl SealingKey {
    /// Canonical base64 of 32 bytes that are not all zero.
    pub fn from_base64(raw: &str) -> Result<Self> {
        if raw.len() != 44 {
            return Err(Error::Unavailable);
        }
        let bytes = Zeroizing::new(STANDARD.decode(raw).map_err(|_| Error::Unavailable)?);
        if bytes.len() != 32
            || STANDARD.encode(bytes.as_slice()) != raw
            || bytes.iter().all(|b| *b == 0)
        {
            return Err(Error::Unavailable);
        }
        let mut key = Zeroizing::new([0; 32]);
        key.copy_from_slice(&bytes);
        Ok(Self { key })
    }

    /// Constant-time comparison, for refusing one key configured for two uses.
    pub fn matches_key(&self, other: &[u8; 32]) -> bool {
        bool::from(self.key.as_ref().ct_eq(other))
    }

    pub fn same_key(&self, other: &SealingKey) -> bool {
        other.matches_key(&self.key)
    }

    fn cipher(&self) -> Result<Aes256Gcm> {
        Aes256Gcm::new_from_slice(self.key.as_ref()).map_err(|_| Error::Unavailable)
    }

    /// `VERSION || nonce || ciphertext+tag` with a fresh random nonce.
    pub fn seal(&self, aad: &[u8], msg: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0; 12];
        OsRng
            .try_fill_bytes(&mut nonce)
            .map_err(|_| Error::Unavailable)?;
        let ciphertext = self
            .cipher()?
            .encrypt(Nonce::from_slice(&nonce), Payload { msg, aad })
            .map_err(|_| Error::Unavailable)?;
        let mut sealed = Vec::with_capacity(SEALED_OVERHEAD + msg.len());
        sealed.push(VERSION);
        sealed.extend_from_slice(&nonce);
        sealed.extend(ciphertext);
        Ok(sealed)
    }

    /// Callers bound the sealed length for their own use before calling.
    pub fn open(&self, aad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        if sealed.len() < SEALED_OVERHEAD || sealed[0] != VERSION {
            return Err(Error::Unavailable);
        }
        self.cipher()?
            .decrypt(
                Nonce::from_slice(&sealed[1..13]),
                Payload {
                    msg: &sealed[13..],
                    aad,
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| Error::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_bytes_are_random_and_bound_to_key_and_aad() {
        let a = SealingKey::from_base64(&STANDARD.encode([17; 32])).unwrap();
        let b = SealingKey::from_base64(&STANDARD.encode([18; 32])).unwrap();
        let sealed = a.seal(b"x", b"secret").unwrap();
        assert_ne!(sealed, a.seal(b"x", b"secret").unwrap());
        assert_eq!(a.open(b"x", &sealed).unwrap().as_slice(), b"secret");
        assert!(a.open(b"y", &sealed).is_err());
        assert!(b.open(b"x", &sealed).is_err());
        for index in [0, 1, 13, sealed.len() - 1] {
            let mut bad = sealed.clone();
            bad[index] ^= 1;
            assert!(a.open(b"x", &bad).is_err());
        }
        assert!(a.open(b"x", &sealed[..SEALED_OVERHEAD - 1]).is_err());
        assert!(a.same_key(&SealingKey::from_base64(&STANDARD.encode([17; 32])).unwrap()));
        assert!(!a.same_key(&b));
        assert!(SealingKey::from_base64(&STANDARD.encode([0; 32])).is_err());
        assert!(SealingKey::from_base64("bad").is_err());
    }
}
