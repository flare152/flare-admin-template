use crate::domain::{
    aggregate::{
        authorization_snapshot::{AuthorizationSnapshot, SessionRevocations},
        rbac::role_binding::BindingScope,
    },
    read_repo::IamReadRepository,
};
use flare_admin_kernel::{Error, Result};

use super::QueryHandler;

impl<R: IamReadRepository> QueryHandler<R> {
    /// The host verifies that the subscribing service is authorized for this scope
    /// before calling the library query. No HTTP endpoint is registered here.
    pub async fn authorization_snapshot(
        &self,
        scope: &BindingScope,
    ) -> Result<AuthorizationSnapshot> {
        if let BindingScope::Tenant(tenant) = scope {
            BindingScope::tenant(tenant).map_err(|_| Error::Forbidden)?;
        }
        self.read.authorization_snapshot(scope).await
    }
    /// Unscoped revocations contain only random session identifiers and are
    /// reserved for a trusted, deployment-wide subscriber.
    pub async fn session_revocations(&self) -> Result<SessionRevocations> {
        self.read.session_revocations().await
    }
}
