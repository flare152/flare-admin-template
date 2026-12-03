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
impl Scope<String> {
    /// A host resource named by the path and owned by `owner` (read through
    /// `TenantResources::owner`): tenant staff reach only their own tenant's resources, and
    /// another tenant's resource is refused the same way whether or not it exists.
    pub fn of_resource(actor: &Actor, resource: &str, owner: &str) -> Result<(Self, TenantId)> {
        if actor.tenant_id.as_deref().is_some_and(|own| own != owner) {
            return Err(Error::Forbidden);
        }
        flare_admin_kernel::required(resource, "resource", 64)?;
        if resource.chars().any(char::is_control) {
            return Err(Error::bad("invalid resource id"));
        }
        let scope = if actor.tenant_id.is_none() {
            Scope::Platform(resource.to_owned())
        } else {
            Scope::Tenant(resource.to_owned())
        };
        Ok((scope, TenantId::new(owner)?))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(tenant: Option<&str>) -> Actor {
        Actor {
            id: "1".into(),
            name: "a".into(),
            tenant_id: tenant.map(str::to_string),
            role: "custom".into(),
            must_change_password: false,
        }
    }

    #[test]
    fn tenant_staff_cannot_reach_another_tenants_resource() {
        assert!(matches!(
            Scope::of_resource(&actor(Some("42")), "res-1", "7"),
            Err(Error::Forbidden)
        ));
        let (own, owner) = Scope::of_resource(&actor(Some("7")), "res-1", "7").unwrap();
        assert_eq!(own, Scope::Tenant("res-1".to_string()));
        assert_eq!(owner.as_str(), "7");
        let (platform, _) = Scope::of_resource(&actor(None), "res-1", "7").unwrap();
        assert!(platform.is_platform());
        assert!(Scope::of_resource(&actor(None), "", "7").is_err());
        assert!(Scope::of_resource(&actor(None), "res-1", "not-a-tenant").is_err());
    }
}
