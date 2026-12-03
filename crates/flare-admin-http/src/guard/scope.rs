//! Tenant scope for a request, resolved once from the actor (C10).
use crate::{
    error::{ApiError, ApiResult},
    guard::access::AuditTenant,
};
use axum::response::{IntoResponse, Response};
use flare_admin_iam::api::Actor;
use flare_admin_kernel::api::TenantId;

/// The actor's own tenant, for tenant-owned data; a platform account has none.
pub fn own_tenant(a: &Actor) -> Result<TenantId, ApiError> {
    let tenant = a.tenant_id.as_deref().ok_or_else(ApiError::forbidden)?;
    Ok(TenantId::new(tenant)?)
}

/// The response, tagged with the target tenant so the request's audit row names it (a platform
/// operator acting on a tenant).
pub fn audited(tenant: &TenantId, body: ApiResult) -> Result<Response, ApiError> {
    let mut response = body?.into_response();
    response
        .extensions_mut()
        .insert(AuditTenant(tenant.as_str().into()));
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ok;

    fn actor(tenant: Option<&str>) -> Actor {
        Actor {
            id: "1".into(),
            name: "staff".into(),
            tenant_id: tenant.map(str::to_owned),
            role: "staff".into(),
            must_change_password: false,
        }
    }

    #[test]
    fn own_tenant_is_the_actor_tenant_and_refuses_a_platform_account() {
        assert_eq!(own_tenant(&actor(Some("42"))).unwrap().as_str(), "42");
        assert_eq!(
            own_tenant(&actor(None)).unwrap_err().status,
            axum::http::StatusCode::FORBIDDEN
        );
    }

    #[test]
    fn audited_responses_name_the_target_tenant() {
        let tenant = TenantId::new("42").unwrap();
        let response = audited(&tenant, ok(serde_json::json!("ok"))).unwrap();
        assert_eq!(response.extensions().get::<AuditTenant>().unwrap().0, "42");
    }
}
