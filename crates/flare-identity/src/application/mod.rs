pub mod commands;
pub mod queries;
use crate::domain::{Actor, Claims, Login, Profile};
use async_trait::async_trait;
use flare_kernel::Result;
use serde_json::Value;
#[async_trait]
pub trait IdentityReadModel: Send + Sync {
    async fn credentials(&self, input: &Login) -> Result<Actor>;
    async fn session(&self, token: &str, claims: &Claims) -> Result<Actor>;
    async fn profile(&self, actor: &Actor) -> Result<Value>;
}
#[async_trait]
pub trait IdentityRepository: Send + Sync {
    async fn attempt(&self, key: &str) -> Result<i32>;
    async fn login(&self, key: &str, token: &str, actor: &Actor) -> Result<()>;
    async fn rotate(&self, old: &str, new: &str, actor: &Actor) -> Result<()>;
    async fn logout(&self, token: &str) -> Result<()>;
    async fn update_profile(&self, actor: &Actor, input: Profile) -> Result<()>;
}
pub trait TokenProvider: Send + Sync {
    fn issue(&self, actor: &Actor) -> Result<String>;
    fn validate(&self, token: &str) -> Result<Claims>;
}

#[derive(serde::Serialize)]
pub struct CaptchaChallenge {
    pub id: String,
    pub image: String,
    pub expires_in: u32,
}
#[async_trait]
pub trait CaptchaProvider: Send + Sync {
    async fn issue(&self, scope: &str, client: &str) -> Result<CaptchaChallenge>;
    async fn verify(&self, scope: &str, id: &str, answer: &str) -> Result<()>;
}
