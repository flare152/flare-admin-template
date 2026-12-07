//! Write side of the IAM context.
use super::aggregate::login_domains::DomainBinding;
use super::aggregate::staff_preferences::StaffPreferences;
use super::aggregate::staff_session::{NewRefreshSession, PersonalToken, RefreshRecord, Rotation};
use super::{Actor, Profile};
use async_trait::async_trait;
use flare_admin_kernel::Result;

#[async_trait]
pub trait IdentityRepository: Send + Sync {
    async fn attempt(&self, key: &str) -> Result<i32>;
    async fn update_profile(&self, actor: &Actor, input: Profile) -> Result<()>;
    /// Replace the actor's own preference document; `NotFound` when the account is gone.
    async fn save_preferences(&self, actor: &Actor, input: &StaffPreferences) -> Result<()>;
}

#[async_trait]
pub trait DomainRepository: Send + Sync {
    async fn replace_domains(&self, bindings: Vec<DomainBinding>) -> Result<()>;
}

#[async_trait]
pub trait StaffSessionStore: Send + Sync {
    /// Persist a new family and clear the login throttle key in one transaction. The employee
    /// row is locked and the presented password verified again under that lock, so a password
    /// change or deactivation committed between credential verification and this insert cannot
    /// leave a session created from the old credential.
    async fn start(
        &self,
        session: NewRefreshSession,
        attempt_key: &str,
        presented_password: &str,
    ) -> Result<()>;
    async fn find_refresh(&self, refresh_hash: &str) -> Result<Option<RefreshRecord>>;
    /// Compare-and-set rotation: the presented hash, generation and non-revoked state must
    /// still match; the previous access jti is revoked if it has not expired yet.
    async fn rotate(&self, rotation: Rotation<'_>) -> Result<()>;
    /// Revoke the whole family and its current access token. Idempotent.
    async fn revoke_family(&self, sid: &str, now_ms: i64) -> Result<()>;
    /// The employee behind a verified access token: the family is live, the jti is the token
    /// currently paired with it and it has not been revoked.
    async fn access_actor(&self, sid: &str, jti: &str, user_id: &str) -> Result<Option<Actor>>;
    /// A live employee by id, for identities the gateway admin partition already verified.
    async fn employee_actor(&self, user_id: &str) -> Result<Option<Actor>>;
    async fn issue_personal_token(
        &self,
        actor: &Actor,
        name: &str,
        token_hash: &str,
        expires_at_ms: i64,
    ) -> Result<PersonalToken>;
    async fn list_personal_tokens(&self, user_id: &str) -> Result<Vec<PersonalToken>>;
    async fn revoke_personal_token(&self, user_id: &str, id: &str, now_ms: i64) -> Result<bool>;
    /// The employee behind a live personal token and the token id; `last_used_at` is refreshed
    /// at most once a minute.
    async fn personal_token_actor(
        &self,
        token_hash: &str,
        now_ms: i64,
    ) -> Result<Option<(Actor, String)>>;
}
