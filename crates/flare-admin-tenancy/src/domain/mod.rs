pub mod aggregate;
pub mod ports;
pub mod read_repo;
pub mod write_repo;
pub use flare_admin_iam::api::Actor;
use flare_admin_kernel::{Error, Result, TenantId};

/// Who acts on a tenant: a platform account on any tenant, or a tenant's staff only inside
/// their own tenant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope<T> {
    /// Platform account acting on any target; audit records the target.
    Platform(T),
    /// Tenant staff acting inside their own tenant.
    Tenant(T),
}
impl Scope<TenantId> {
    /// The tenant named by the path, as the authenticated actor may reach it.
    pub fn of(actor: &Actor, tenant: &TenantId) -> Result<Self> {
        match &actor.tenant_id {
            None => Ok(Scope::Platform(tenant.clone())),
            Some(own) if own == tenant.as_str() => Ok(Scope::Tenant(tenant.clone())),
            _ => Err(Error::Forbidden),
        }
    }
}
impl<T> Scope<T> {
    pub fn target(&self) -> &T {
        match self {
            Scope::Platform(t) | Scope::Tenant(t) => t,
        }
    }
    pub fn is_platform(&self) -> bool {
        matches!(self, Scope::Platform(_))
    }
}
