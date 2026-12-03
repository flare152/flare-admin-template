use crate::interface::http::iam::session::StaffKeys;
use flare_admin_iam::api::IamKeys;
use std::{env, net::SocketAddr, sync::Arc};

pub struct Config {
    pub database_url: String,
    /// Staff-session verification keys (`FLARE_IAM_SIGNING_KEY`, required: the cookie session
    /// is the only staff login).
    pub iam_keys: Arc<IamKeys>,
    /// Signing half of the same key for cookie staff sessions and personal tokens.
    pub staff_keys: Arc<StaffKeys>,
    pub bind: SocketAddr,
    pub trusted_proxies: crate::interface::http::guard::client_ip::TrustedProxies,
    pub deployment: flare_admin_iam::api::Deployment,
    /// Cap human verification (`CAP_*`); unconfigured when neither key is set.
    pub captcha: flare_admin_iam::api::Captcha,
    /// The staff-mail SMTP relay (`FLARE_STAFF_SMTP_*`), when one is configured.
    pub smtp: Option<flare_admin_iam::api::SmtpConfig>,
}

/// Reads one non-empty variable.
fn var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

/// Missing Cap keys are supported while policies are off. A partial configuration fails
/// startup instead of hiding a typo. Errors name variables, never values.
fn captcha(read: impl Fn(&str) -> Option<String>) -> anyhow::Result<flare_admin_iam::api::Captcha> {
    let (site_key, secret) = (read("CAP_SITE_KEY"), read("CAP_SECRET_KEY"));
    if site_key.is_none() && secret.is_none() {
        return Ok(flare_admin_iam::api::Captcha::default());
    }
    let need = |value: Option<String>, name: &str| {
        value.ok_or_else(|| anyhow::anyhow!("missing Cap configuration: {name}"))
    };
    flare_admin_iam::api::Captcha::new(flare_admin_iam::api::CaptchaConfig {
        internal_url: need(read("CAP_INTERNAL_URL"), "CAP_INTERNAL_URL")?,
        public_url: need(read("CAP_PUBLIC_URL"), "CAP_PUBLIC_URL")?,
        site_key: need(site_key, "CAP_SITE_KEY")?,
        secret: zeroize::Zeroizing::new(need(secret, "CAP_SECRET_KEY")?),
    })
}

/// The SMTP relay when `FLARE_STAFF_SMTP_HOST` is set; the port defaults to 587 and the
/// username and password come together or not at all.
fn smtp(
    read: impl Fn(&str) -> Option<String>,
) -> anyhow::Result<Option<flare_admin_iam::api::SmtpConfig>> {
    let Some(host) = read("FLARE_STAFF_SMTP_HOST") else {
        return Ok(None);
    };
    let invalid = || anyhow::anyhow!("staff SMTP configuration is invalid");
    let credentials = match (
        read("FLARE_STAFF_SMTP_USERNAME"),
        read("FLARE_STAFF_SMTP_PASSWORD"),
    ) {
        (Some(user), Some(password)) => Some((user, zeroize::Zeroizing::new(password))),
        (None, None) => None,
        _ => return Err(invalid()),
    };
    Ok(Some(flare_admin_iam::api::SmtpConfig {
        host,
        port: match read("FLARE_STAFF_SMTP_PORT") {
            Some(port) => port.parse().map_err(|_| invalid())?,
            None => 587,
        },
        from: read("FLARE_STAFF_SMTP_FROM").ok_or_else(invalid)?,
        credentials,
    }))
}

pub(crate) fn signing_key(
    material: Option<&str>,
    kid: Option<&str>,
) -> anyhow::Result<Option<(String, ed25519_dalek::SigningKey)>> {
    use base64::Engine;
    use ed25519_dalek::{SigningKey, pkcs8::DecodePrivateKey};
    let Some(material) = material.map(str::trim).filter(|m| !m.is_empty()) else {
        return Ok(None);
    };
    let kid = kid.unwrap_or("iam-1").trim();
    anyhow::ensure!(
        kid.strip_prefix("iam-").is_some_and(|n| {
            !n.is_empty()
                && n.len() <= 20
                && !n.starts_with('0')
                && n.bytes().all(|b| b.is_ascii_digit())
        }),
        "FLARE_IAM_KEY_ID must be iam-<number>"
    );
    let document: Vec<u8> = if material.contains("-----BEGIN ") {
        material.as_bytes().to_vec()
    } else {
        base64::engine::general_purpose::STANDARD
            .decode(material)
            .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(material))
            .map_err(|_| anyhow::anyhow!("FLARE_IAM_SIGNING_KEY is neither PEM nor base64"))?
    };
    let key = if document.starts_with(b"-----BEGIN ") {
        SigningKey::from_pkcs8_pem(
            std::str::from_utf8(&document)
                .map_err(|_| anyhow::anyhow!("FLARE_IAM_SIGNING_KEY has invalid encoding"))?,
        )
    } else {
        SigningKey::from_pkcs8_der(&document)
    }
    .map_err(|_| anyhow::anyhow!("FLARE_IAM_SIGNING_KEY is not an Ed25519 PKCS#8 key"))?;
    Ok(Some((kid.to_owned(), key)))
}
#[cfg(test)]
fn iam_keys(material: Option<&str>, kid: Option<&str>) -> anyhow::Result<IamKeys> {
    Ok(match signing_key(material, kid)? {
        None => IamKeys::none(),
        Some((kid, key)) => IamKeys::ed25519(&kid, key.verifying_key().as_bytes()),
    })
}
impl Config {
    pub fn load() -> anyhow::Result<Self> {
        dotenvy::dotenv().ok();
        let (kid, key) = signing_key(
            env::var("FLARE_IAM_SIGNING_KEY").ok().as_deref(),
            env::var("FLARE_IAM_KEY_ID").ok().as_deref(),
        )?
        .ok_or_else(|| anyhow::anyhow!("FLARE_IAM_SIGNING_KEY is required"))?;
        let public_jwks = match env::var("FLARE_IAM_PUBLIC_KEYS_JWKS") {
            Ok(value) => Some(value),
            Err(env::VarError::NotPresent) => None,
            Err(_) => anyhow::bail!("invalid FLARE_IAM_PUBLIC_KEYS_JWKS"),
        };
        let mut staff_keys = StaffKeys::from_keyset(&kid, &key, public_jwks.as_deref())?;
        match env::var("FLARE_STAFF_BREAK_GLASS_IDS") {
            Ok(raw) => {
                staff_keys.break_glass = flare_admin_iam::api::Policy::parse(&raw)
                    .map_err(|_| anyhow::anyhow!("FLARE_STAFF_BREAK_GLASS_IDS is invalid"))?
            }
            Err(env::VarError::NotPresent) => {}
            Err(_) => anyhow::bail!("FLARE_STAFF_BREAK_GLASS_IDS is invalid"),
        }
        match env::var("FLARE_STAFF_MFA_ENCRYPTION_KEY") {
            Ok(raw) => {
                let cipher = flare_admin_iam::api::MfaCipher::from_base64(&raw)
                    .map_err(|_| anyhow::anyhow!("FLARE_STAFF_MFA_ENCRYPTION_KEY is invalid"))?;
                anyhow::ensure!(
                    !cipher.matches_key(&key.to_bytes()),
                    "MFA encryption key must be independent of IAM signing material"
                );
                staff_keys.mfa_cipher = Some(Arc::new(cipher));
            }
            Err(env::VarError::NotPresent) => {}
            Err(_) => anyhow::bail!("FLARE_STAFF_MFA_ENCRYPTION_KEY is invalid"),
        }
        match (
            env::var("FLARE_STAFF_MAIL_ENCRYPTION_KEY"),
            env::var("FLARE_STAFF_MAIL_ORIGINS"),
        ) {
            (Ok(raw), Ok(origins)) => {
                let config = flare_admin_iam::api::MailConfig::new(&raw, &origins)
                    .map_err(|_| anyhow::anyhow!("staff mail configuration is invalid"))?;
                anyhow::ensure!(
                    !config.matches_key(&key.to_bytes())
                        && !staff_keys
                            .mfa_cipher
                            .as_ref()
                            .is_some_and(|mfa| config.matches_mfa(mfa)),
                    "mail encryption key must be independent of IAM and MFA material"
                );
                staff_keys.mail = Some(Arc::new(config));
            }
            (Err(env::VarError::NotPresent), Err(env::VarError::NotPresent)) => {}
            _ => anyhow::bail!("staff mail configuration is incomplete"),
        }
        let staff_keys = Arc::new(staff_keys);
        let iam_keys = Arc::new(staff_keys.projection_keys.clone());
        let mode = match env::var("APP_MODE")
            .unwrap_or_else(|_| "multi".into())
            .as_str()
        {
            "single" => flare_admin_iam::api::AppMode::Single,
            "multi" => flare_admin_iam::api::AppMode::Multi,
            _ => anyhow::bail!("APP_MODE must be single or multi"),
        };
        let entry_hosts = env::var("APP_ENTRY_HOSTS")
            .unwrap_or_else(|_| "localhost,127.0.0.1".into())
            .split(',')
            .map(|v| flare_admin_iam::api::normalize_host(v.trim()))
            .collect::<Result<Vec<_>, _>>()?;
        anyhow::ensure!(
            !entry_hosts.is_empty(),
            "APP_ENTRY_HOSTS must contain an application host"
        );
        Ok(Self {
            captcha: captcha(var)?,
            smtp: smtp(var)?,
            deployment: flare_admin_iam::api::Deployment {
                mode,
                entry_hosts,
                default_tenant_code: env::var("APP_DEFAULT_TENANT")
                    .unwrap_or_else(|_| "default".into()),
            },
            database_url: env::var("DATABASE_URL")?,
            iam_keys,
            staff_keys,
            trusted_proxies: crate::interface::http::guard::client_ip::TrustedProxies::parse(
                &env::var("TRUSTED_PROXIES").unwrap_or_default(),
            )?,
            bind: env::var("BIND_ADDRESS")
                .unwrap_or_else(|_| "127.0.0.1:8088".into())
                .parse()?,
        })
    }
}

#[cfg(test)]
mod tests {
    fn reader(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    #[test]
    fn captcha_is_unconfigured_without_keys_and_partial_configuration_fails() {
        assert!(super::captcha(reader(&[])).is_ok());
        let Err(partial) = super::captcha(reader(&[("CAP_SITE_KEY", "site")])) else {
            panic!("a partial Cap configuration must fail");
        };
        assert!(partial.to_string().contains("CAP_INTERNAL_URL"));
        assert!(
            super::captcha(reader(&[
                ("CAP_SITE_KEY", "site"),
                ("CAP_SECRET_KEY", "secret"),
                ("CAP_INTERNAL_URL", "http://127.0.0.1:3000"),
                ("CAP_PUBLIC_URL", "https://cap.example"),
            ]))
            .is_ok()
        );
    }

    #[test]
    fn smtp_reads_its_relay_and_requires_paired_credentials() {
        assert!(super::smtp(reader(&[])).unwrap().is_none());
        let relay = super::smtp(reader(&[
            ("FLARE_STAFF_SMTP_HOST", "smtp.example"),
            ("FLARE_STAFF_SMTP_FROM", "ops@example.com"),
        ]))
        .unwrap()
        .unwrap();
        assert_eq!((relay.port, relay.credentials.is_none()), (587, true));
        assert!(
            super::smtp(reader(&[
                ("FLARE_STAFF_SMTP_HOST", "smtp.example"),
                ("FLARE_STAFF_SMTP_FROM", "ops@example.com"),
                ("FLARE_STAFF_SMTP_USERNAME", "ops"),
            ]))
            .is_err()
        );
        assert!(
            super::smtp(reader(&[
                ("FLARE_STAFF_SMTP_HOST", "smtp.example"),
                ("FLARE_STAFF_SMTP_FROM", "ops@example.com"),
                ("FLARE_STAFF_SMTP_PORT", "x"),
            ]))
            .is_err()
        );
    }
    #[test]
    fn iam_keys_accept_pem_or_base64_and_reject_bad_kid() {
        use ed25519_dalek::{SigningKey, pkcs8::EncodePrivateKey};
        let key = SigningKey::from_bytes(&[9; 32]);
        let pem = key.to_pkcs8_pem(Default::default()).unwrap();
        let keys = super::iam_keys(Some(&pem), None).unwrap();
        assert_eq!(keys.jwks["keys"][0]["kid"], "iam-1");
        assert_eq!(keys.jwks["keys"][0]["crv"], "Ed25519");
        use base64::Engine;
        let der = key.to_pkcs8_der().unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(der.as_bytes());
        let keys = super::iam_keys(Some(&encoded), Some("iam-2")).unwrap();
        assert_eq!(keys.jwks["keys"][0]["kid"], "iam-2");
        assert!(
            super::iam_keys(None, None).unwrap().jwks["keys"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(super::iam_keys(Some(&pem), Some("bad kid")).is_err());
        assert!(super::iam_keys(Some(&pem), Some("iam-01")).is_err());
        assert!(super::iam_keys(Some(&pem), Some("gateway")).is_err());
        assert!(super::iam_keys(Some("not-a-key"), None).is_err());
        let (kid, key) = super::signing_key(Some(&pem), Some("iam-7"))
            .unwrap()
            .unwrap();
        let staff = super::StaffKeys::from_signing_key(&kid, &key).unwrap();
        assert_eq!(staff.kid, "iam-7");
    }
}
