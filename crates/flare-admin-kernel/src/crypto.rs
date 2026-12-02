//! 密码等对称侧密码学能力（Argon2 PHC 字符串，与常见 `password_hash` crate 生态对齐）。

use argon2::Argon2;
use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};

/// Password hashing failure; IAM maps it onto `IamCoreError` with the same variants.
#[derive(Debug, Clone, thiserror::Error)]
pub enum PasswordError {
    #[error("validation failed: {0}")]
    Validation(String),
    #[error("cryptography error: {0}")]
    Cryptography(String),
}

pub fn hash_password(plain: &str) -> Result<String, PasswordError> {
    if plain.len() < 12 || plain.len() > 256 {
        return Err(PasswordError::Validation("密码长度须为 12–256 字节".into()));
    }
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    argon2
        .hash_password(plain.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| PasswordError::Cryptography(e.to_string()))
}

pub fn verify_password(plain: &str, phc: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(phc) else {
        return false;
    };
    Argon2::default()
        .verify_password(plain.as_bytes(), &parsed)
        .is_ok()
}

/// Generate an unpredictable reset password from the OS random source.
pub fn random_password() -> String {
    let mut bytes = [0u8; 24];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
