//! Tenant wire DTOs.
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateTenantRequest {
    pub code: String,
    pub name: String,
    pub owner: InitialOwnerRequest,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitialOwnerRequest {
    pub username: String,
    pub display_name: String,
    pub password: String,
    pub phone: Option<String>,
    pub email: Option<String>,
}
impl From<CreateTenantRequest> for flare_admin_tenancy::api::CreateTenantCommand {
    fn from(v: CreateTenantRequest) -> Self {
        let o = v.owner;
        Self {
            code: v.code,
            name: v.name,
            owner: flare_admin_tenancy::api::InitialOwner {
                username: o.username,
                display_name: o.display_name,
                password: o.password,
                phone: o.phone,
                email: o.email,
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateTenantPatch {
    pub name: Option<String>,
    pub is_active: Option<bool>,
    pub revision: i32,
}
impl From<UpdateTenantPatch> for flare_admin_tenancy::api::UpdateTenantCommand {
    fn from(v: UpdateTenantPatch) -> Self {
        Self {
            name: v.name,
            is_active: v.is_active,
            revision: v.revision,
        }
    }
}
