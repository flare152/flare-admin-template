use super::*;
use flare_kernel::Error;
pub struct LoginResult {
    pub token: String,
    pub actor: Actor,
}
pub struct CommandHandler<R, Q, J> {
    pub repository: R,
    pub read: Q,
    pub tokens: J,
}
impl<R: IdentityRepository, Q: IdentityReadModel, J: TokenProvider> CommandHandler<R, Q, J> {
    pub async fn login(&self, input: Login) -> Result<LoginResult> {
        input.validate()?;
        let key = input.throttle_key();
        if self.repository.attempt(&key).await? > 10 {
            return Err(Error::RateLimited);
        }
        let actor = self.read.credentials(&input).await?;
        let token = self.tokens.issue(&actor)?;
        self.repository.login(&key, &token, &actor).await?;
        Ok(LoginResult { token, actor })
    }
    pub async fn refresh(&self, old: &str) -> Result<String> {
        let c = self.tokens.validate(old)?;
        let actor = self.read.session(old, &c).await?;
        crate::domain::validate_identity(&actor, &c)?;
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
