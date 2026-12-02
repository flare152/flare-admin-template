//! Shared Cap HTTP adapter. Business policies and authentication remain with callers.
//!
//! A Cap proof is consumed by the provider's atomic GETDEL operation. It is not
//! an identity credential and is not cryptographically bound to an app/action.
//! Never retry verification: a timeout may happen after the proof was consumed.

use std::{fmt, time::Duration};

use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};

const VERIFY_DEADLINE: Duration = Duration::from_secs(3);
const MAX_TOKEN_BYTES: usize = 4096;
const MAX_RESPONSE_BYTES: usize = 8192;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct HumanVerificationOptions {
    pub required: bool,
    pub provider: String,
    pub api_endpoint: Option<String>,
}

#[derive(Clone, Copy, Debug, thiserror::Error, PartialEq, Eq)]
pub enum HumanVerificationError {
    #[error("human verification is required")]
    Required,
    #[error("human verification proof is invalid or expired")]
    Invalid,
    #[error("human verification is temporarily unavailable")]
    Unavailable,
}

/// Configuration errors contain names only, never environment values or secrets.
#[derive(Debug, thiserror::Error)]
pub enum CapConfigurationError {
    #[error("missing Cap configuration: {0}")]
    Missing(&'static str),
    #[error("invalid Cap configuration: {0}")]
    Invalid(&'static str),
    #[error("cannot initialize Cap HTTP client")]
    Client,
}

#[derive(Clone)]
pub struct CapVerifier {
    configured: Option<ConfiguredVerifier>,
}

#[derive(Clone)]
struct ConfiguredVerifier {
    client: Client,
    verify_endpoint: Url,
    public_endpoint: String,
    site_key: String,
    secret_key: String,
}

impl fmt::Debug for CapVerifier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CapVerifier")
            .field("configured", &self.configured.is_some())
            .finish_non_exhaustive()
    }
}

impl CapVerifier {
    pub fn unconfigured() -> Self {
        Self { configured: None }
    }

    /// Missing profile keys are supported while policies are off. Partial or
    /// malformed explicit configuration fails startup instead of hiding a typo.
    pub fn from_env() -> Result<Self, CapConfigurationError> {
        let [internal_name, public_name, site_name, secret_name] = [
            "CAP_INTERNAL_URL",
            "CAP_PUBLIC_URL",
            "CAP_SITE_KEY",
            "CAP_SECRET_KEY",
        ];
        let read = |name| std::env::var(name).ok().filter(|value| !value.is_empty());
        let site_key = read(site_name);
        let secret_key = read(secret_name);
        if site_key.is_none() && secret_key.is_none() {
            return Ok(Self::unconfigured());
        }
        Self::new(
            &read(internal_name).ok_or(CapConfigurationError::Missing(internal_name))?,
            &read(public_name).ok_or(CapConfigurationError::Missing(public_name))?,
            &site_key.ok_or(CapConfigurationError::Missing(site_name))?,
            &secret_key.ok_or(CapConfigurationError::Missing(secret_name))?,
        )
    }

    /// URLs are deployment-owned; they must never come from an auth request.
    pub fn new(
        internal_url: &str,
        public_url: &str,
        site_key: &str,
        secret_key: &str,
    ) -> Result<Self, CapConfigurationError> {
        if site_key.is_empty()
            || site_key.len() > 128
            || !site_key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(CapConfigurationError::Invalid("site key"));
        }
        if secret_key.is_empty() || secret_key.len() > 4096 {
            return Err(CapConfigurationError::Invalid("secret key"));
        }
        let mut verify_endpoint = base_url(internal_url, "internal URL")?;
        let mut public_endpoint = base_url(public_url, "public URL")?;
        verify_endpoint
            .path_segments_mut()
            .map_err(|_| CapConfigurationError::Invalid("internal URL"))?
            .pop_if_empty()
            .push(site_key)
            .push("siteverify");
        public_endpoint
            .path_segments_mut()
            .map_err(|_| CapConfigurationError::Invalid("public URL"))?
            .pop_if_empty()
            .push(site_key)
            .push("");
        let client = Client::builder()
            // This is a private service link. Environment proxy settings must
            // never forward site secrets to a machine-wide outbound proxy.
            .no_proxy()
            .timeout(VERIFY_DEADLINE)
            .connect_timeout(VERIFY_DEADLINE)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| CapConfigurationError::Client)?;
        Ok(Self {
            configured: Some(ConfiguredVerifier {
                client,
                verify_endpoint,
                public_endpoint: public_endpoint.into(),
                site_key: site_key.to_owned(),
                secret_key: secret_key.to_owned(),
            }),
        })
    }

    /// required remains true when misconfigured; absence never means bypass.
    pub fn public_options(&self, required: bool) -> HumanVerificationOptions {
        HumanVerificationOptions {
            required,
            provider: "cap".to_owned(),
            api_endpoint: required
                .then(|| {
                    self.configured
                        .as_ref()
                        .map(|config| config.public_endpoint.clone())
                })
                .flatten(),
        }
    }

    pub async fn verify_if_required(
        &self,
        required: bool,
        token: Option<&str>,
    ) -> Result<(), HumanVerificationError> {
        if !required {
            return Ok(());
        }
        self.verify(token).await
    }

    pub async fn verify(&self, token: Option<&str>) -> Result<(), HumanVerificationError> {
        let token = token
            .filter(|token| !token.is_empty())
            .ok_or(HumanVerificationError::Required)?;
        if token.len() > MAX_TOKEN_BYTES
            || token.bytes().any(|byte| !byte.is_ascii_graphic())
            || token.split(':').count() != 3
        {
            return Err(HumanVerificationError::Invalid);
        }
        let config = self
            .configured
            .as_ref()
            .ok_or(HumanVerificationError::Unavailable)?;
        if !token
            .strip_prefix(&config.site_key)
            .is_some_and(|suffix| suffix.starts_with(':'))
        {
            return Err(HumanVerificationError::Invalid);
        }
        tokio::time::timeout(VERIFY_DEADLINE, verify_once(config, token))
            .await
            .map_err(|_| HumanVerificationError::Unavailable)?
    }
}

fn base_url(value: &str, name: &'static str) -> Result<Url, CapConfigurationError> {
    let url = Url::parse(value).map_err(|_| CapConfigurationError::Invalid(name))?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(CapConfigurationError::Invalid(name));
    }
    Ok(url)
}

#[derive(Deserialize)]
struct VerifyResponse {
    success: bool,
    #[serde(default)]
    error: Option<String>,
}

async fn verify_once(
    config: &ConfiguredVerifier,
    token: &str,
) -> Result<(), HumanVerificationError> {
    // Do not derive Debug on this body, log it, or propagate reqwest errors:
    // errors and diagnostic URLs must not expose credentials or proof tokens.
    let mut response = config
        .client
        .post(config.verify_endpoint.clone())
        .json(&serde_json::json!({"secret": config.secret_key, "response": token}))
        .send()
        .await
        .map_err(|_| HumanVerificationError::Unavailable)?;
    let status = response.status();
    if !matches!(
        status,
        StatusCode::OK | StatusCode::BAD_REQUEST | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ) {
        return Err(HumanVerificationError::Unavailable);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| HumanVerificationError::Unavailable)?
    {
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(HumanVerificationError::Unavailable);
        }
        body.extend_from_slice(&chunk);
    }
    let result: VerifyResponse =
        serde_json::from_slice(&body).map_err(|_| HumanVerificationError::Unavailable)?;
    if result.error.as_deref() == Some("Invalid site key or secret") {
        return Err(HumanVerificationError::Unavailable);
    }
    if status.is_success() && result.success {
        Ok(())
    } else if status.is_success()
        || matches!(
            result.error.as_deref(),
            Some("Token not found" | "Token expired" | "Missing required parameters")
        )
    {
        Err(HumanVerificationError::Invalid)
    } else {
        Err(HumanVerificationError::Unavailable)
    }
}
