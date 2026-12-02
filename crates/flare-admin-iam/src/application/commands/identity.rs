use crate::domain::identity::*;
use flare_admin_kernel::Result;
use flare_admin_kernel::{
    Error,
    fault::{Fault, FaultKind},
};
pub struct LoginResult {
    pub token: String,
    pub actor: Actor,
}
pub struct CommandHandler<R, Q, J, C> {
    pub repository: R,
    pub read: Q,
    pub tokens: J,
    pub captcha: C,
}
impl<R: IdentityRepository, Q: IdentityReadModel, J: TokenProvider, C: CaptchaProvider>
    CommandHandler<R, Q, J, C>
{
    pub async fn issue_captcha(
        &self,
        policy: crate::domain::identity::LoginPolicy,
        client: &str,
    ) -> Result<CaptchaChallenge> {
        if !policy.captcha_enabled {
            return Err(Error::bad("当前未开启验证码"));
        }
        self.captcha.issue(policy.scope(), client).await
    }
    pub async fn login(
        &self,
        mut input: Login,
        policy: crate::domain::identity::LoginPolicy,
    ) -> Result<LoginResult> {
        input.validate()?;
        input.tenant_code = policy.tenant_code.clone();
        let key = format!(
            "{}:{}",
            policy.scope(),
            input.username.trim().to_lowercase()
        );
        if self.repository.attempt(&key).await? > 10 {
            return Err(Error::RateLimited);
        }
        if policy.captcha_enabled {
            self.captcha
                .verify(
                    policy.scope(),
                    input.captcha_id.as_deref().unwrap_or(""),
                    input.captcha_answer.as_deref().unwrap_or(""),
                )
                .await?;
        }
        let actor = self
            .read
            .credentials(&input)
            .await
            .map_err(|error| match error {
                Error::Unauthorized => {
                    Fault::new(FaultKind::Authentication, "error.auth.failed").into()
                }
                other => other,
            })?;
        if actor.tenant_id != policy.tenant_id
            && !(policy.allow_platform && actor.tenant_id.is_none() && actor.role == "super_admin")
        {
            return Err(Fault::new(FaultKind::Authentication, "error.auth.failed").into());
        }
        let token = self.tokens.issue(&actor)?;
        self.repository.login(&key, &token, &actor).await?;
        Ok(LoginResult { token, actor })
    }
    pub async fn refresh(&self, old: &str) -> Result<String> {
        let c = self.tokens.validate(old)?;
        let actor = self.read.session(old, &c).await?;
        crate::domain::identity::validate_identity(&actor, &c)?;
        let token = self.tokens.issue(&actor)?;
        self.repository.rotate(old, &token, &actor).await?;
        Ok(token)
    }
    pub async fn logout(&self, token: &str) -> Result<()> {
        self.repository.logout(token).await
    }
    pub async fn update_profile(&self, actor: &Actor, input: Profile) -> Result<()> {
        input.validate()?;
        self.repository.update_profile(actor, input).await
    }
}
