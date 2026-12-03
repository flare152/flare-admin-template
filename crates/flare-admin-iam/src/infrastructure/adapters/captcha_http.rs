//! Cap is an optional infrastructure dependency. Required policies fail closed when unconfigured.
use super::cap_verifier::{CapVerifier, HumanVerificationError, HumanVerificationOptions};
use crate::domain::ports::CaptchaProvider;
use async_trait::async_trait;
use flare_admin_kernel::{Error, Result};
use zeroize::Zeroizing;

/// A configured Cap deployment. The host reads it from its own configuration; the URLs are
/// deployment-owned and never come from a request.
pub struct CaptchaConfig {
    pub internal_url: String,
    pub public_url: String,
    pub site_key: String,
    pub secret: Zeroizing<String>,
}

#[derive(Clone)]
pub struct Captcha {
    verifier: CapVerifier,
}

impl Default for Captcha {
    fn default() -> Self {
        Self {
            verifier: CapVerifier::unconfigured(),
        }
    }
}

impl Captcha {
    /// A configured verifier; `Captcha::default()` is the unconfigured one, under which a
    /// required policy fails closed.
    pub fn new(config: CaptchaConfig) -> anyhow::Result<Self> {
        Ok(Self {
            verifier: CapVerifier::new(
                &config.internal_url,
                &config.public_url,
                &config.site_key,
                &config.secret,
            )?,
        })
    }

    pub fn public_options(&self, required: bool) -> HumanVerificationOptions {
        self.verifier.public_options(required)
    }
}

#[async_trait]
impl CaptchaProvider for Captcha {
    async fn verify(&self, token: Option<&str>) -> Result<()> {
        self.verifier
            .verify(token)
            .await
            .map_err(|error| match error {
                HumanVerificationError::Required => Error::bad("请完成人机验证"),
                HumanVerificationError::Invalid => Error::bad("人机验证已失效，请重试"),
                HumanVerificationError::Unavailable => Error::Unavailable,
            })
    }
}
