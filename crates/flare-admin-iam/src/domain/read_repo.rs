//! Read side of the IAM context.
use super::aggregate::login_domains::{DomainBinding, Realm};
use super::aggregate::staff_authority::StaffAuthority;
use super::aggregate::{
    authorization_snapshot::{AuthorizationSnapshot, SessionRevocations},
    rbac::role_binding::BindingScope,
};
use super::{Actor, Login};
use async_trait::async_trait;
use flare_admin_kernel::Result;
use serde_json::Value;

#[async_trait]
pub trait IdentityReadModel: Send + Sync {
    async fn credentials(&self, input: &Login) -> Result<Actor>;
    async fn profile(&self, actor: &Actor) -> Result<Value>;
}

#[async_trait]
pub trait DomainReadModel: Send + Sync {
    async fn domains(&self) -> Result<Vec<DomainBinding>>;
    async fn bound_tenant(&self, host: &str) -> Result<Option<Realm>>;
    async fn tenant_by_code(&self, code: &str) -> Result<Realm>;
}

/// A staff member's fresh authority, each read in one authoritative snapshot.
#[async_trait]
pub trait StaffAuthorityReadModel: Send + Sync {
    /// The employee's authority within `tenant` (platform scope when `None`).
    async fn authority(&self, subject: &str, tenant: Option<&str>) -> Result<StaffAuthority>;
    /// As [`Self::authority`], only while the verified credential (`session:<sid>` or
    /// `pat:<id>`) is still live for that subject and scope, read in the same snapshot. A
    /// signed context that names the credential is not a grant by itself.
    async fn credential_authority(
        &self,
        subject: &str,
        tenant: Option<&str>,
        credential: &str,
    ) -> Result<StaffAuthority>;
}

/// Read port for verification material. The owner scopes every read to one platform or tenant.
#[async_trait]
pub trait IamReadRepository: Send + Sync {
    async fn authorization_snapshot(&self, scope: &BindingScope) -> Result<AuthorizationSnapshot>;
    async fn session_revocations(&self) -> Result<SessionRevocations>;
}
