//! Staff mail is an IAM-owned effect, not IM Server's end-user verification code path.
mod delivery;
mod owner;
use super::role_bundle::{IamKeys, ProjectionOutbox};
pub use delivery::{MailDelivery, SmtpConfig, SmtpDelivery};
use flare_admin_kernel::{Error, Result, crypto::SealingKey};
use sqlx::PgPool;
use std::{collections::BTreeMap, sync::Arc};
use zeroize::Zeroizing;

/// No Debug/Serialize. Independent API/worker key; SMTP auth is worker-only.
pub struct MailConfig {
    key: SealingKey,
    origins: BTreeMap<String, String>,
}
impl MailConfig {
    pub fn new(key: &str, origins: &str) -> Result<Self> {
        if origins.len() > 8192 {
            return Err(Error::Unavailable);
        }
        let key = SealingKey::from_base64(key)?;
        let mut map = BTreeMap::new();
        for raw in origins.split(',') {
            let u = url::Url::parse(raw).map_err(|_| Error::Unavailable)?;
            if u.scheme() != "https"
                || !u.username().is_empty()
                || u.password().is_some()
                || u.query().is_some()
                || u.fragment().is_some()
                || u.path() != "/"
                || map.len() >= 32
            {
                return Err(Error::Unavailable);
            }
            let host = u.host_str().ok_or(Error::Unavailable)?.to_ascii_lowercase();
            if map.insert(host, u.origin().ascii_serialization()).is_some() {
                return Err(Error::Unavailable);
            }
        }
        if map.is_empty() {
            return Err(Error::Unavailable);
        }
        Ok(Self { key, origins: map })
    }
    pub fn matches_key(&self, other: &[u8; 32]) -> bool {
        self.key.matches_key(other)
    }
    pub fn matches_mfa(&self, other: &super::super::adapters::mfa_cipher_aes::MfaCipher) -> bool {
        other.sealing_key().same_key(&self.key)
    }
    fn link(&self, realm: &str, token: &str) -> Result<Zeroizing<String>> {
        Ok(Zeroizing::new(format!(
            "{}/staff-recovery#token={token}",
            self.origins.get(realm).ok_or(Error::Forbidden)?
        )))
    }
    fn seal(&self, id: &str, subject: &str, bytes: &[u8]) -> Result<Vec<u8>> {
        if bytes.len() > 16384 {
            return Err(Error::Unavailable);
        }
        let aad = format!("flare-platform/staff-mail/v1\0{id}\0{subject}");
        self.key.seal(aad.as_bytes(), bytes)
    }
    fn open(&self, id: &str, subject: &str, bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        if !(30..=16413).contains(&bytes.len()) || bytes[0] != 1 {
            return Err(Error::Unavailable);
        }
        let aad = format!("flare-platform/staff-mail/v1\0{id}\0{subject}");
        self.key.open(aad.as_bytes(), bytes)
    }
}
pub struct StaffMail {
    pool: PgPool,
    keys: IamKeys,
    outbox: Arc<dyn ProjectionOutbox>,
    config: Arc<MailConfig>,
}
impl StaffMail {
    pub fn new(
        pool: PgPool,
        keys: IamKeys,
        outbox: Arc<dyn ProjectionOutbox>,
        config: Arc<MailConfig>,
    ) -> Self {
        Self {
            pool,
            keys,
            outbox,
            config,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    #[test]
    fn staff_mail_key_and_links_are_independent_bounded_and_bound_to_record() {
        let key = STANDARD.encode([33; 32]);
        let a = MailConfig::new(&key, "https://console.localhost").unwrap();
        let sealed = a.seal("one", "101", b"private link").unwrap();
        assert_eq!(
            a.open("one", "101", &sealed).unwrap().as_slice(),
            b"private link"
        );
        assert!(a.open("two", "101", &sealed).is_err());
        assert!(a.open("one", "102", &sealed).is_err());
        assert!(
            MailConfig::new(&STANDARD.encode([34; 32]), "https://console.localhost")
                .unwrap()
                .open("one", "101", &sealed)
                .is_err()
        );
        assert!(a.link("evil.example", "token").is_err());
        assert_eq!(
            &*a.link("console.localhost", "nonce").unwrap(),
            "https://console.localhost/staff-recovery#token=nonce"
        );
        for origin in [
            "http://console.localhost",
            "https://user@console.localhost",
            "https://console.localhost/path",
            "https://console.localhost/?next=evil",
        ] {
            assert!(MailConfig::new(&key, origin).is_err());
        }
        assert!(MailConfig::new(&STANDARD.encode([0; 32]), "https://console.localhost").is_err());
    }
}
