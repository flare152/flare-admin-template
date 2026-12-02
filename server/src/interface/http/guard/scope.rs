//! Tenant scope for a request, resolved once from the actor (C10).
use crate::{error::ApiError, interface::http::guard::access::Actor};
use flare_admin_kernel::api::TenantId;
use flare_admin_tenancy::api::Scope;
pub(crate) fn scope(a: &Actor, tenant_id: &str) -> Result<Scope<TenantId>, ApiError> {
    let tenant = TenantId::new(tenant_id)?;
    Ok(Scope::of(a, &tenant)?)
}
/// The actor's own tenant, for tenant-owned data; a platform account has none.
pub(crate) fn own_tenant(a: &Actor) -> Result<TenantId, ApiError> {
    let tenant = a.tenant_id.as_deref().ok_or_else(ApiError::forbidden)?;
    Ok(TenantId::new(tenant)?)
}
