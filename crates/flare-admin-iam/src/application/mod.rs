use crate::IamCoreError;
use crate::domain::dto::{
    AdminNavigationDto, EmployeeDto, HttpRoutePolicy, PermissionCodeDto, PermissionDto,
    PermissionPageDto, PermissionParentSelectNodeDto, PermissionUpsertDto,
    PreparedTenantInitialAdmin, RoleDto, TenantCreatePayload, TenantDto, TenantInitialAdminPayload,
    TenantProvisionInput, TenantUpdatePayload,
};
use crate::domain::repository::{EmployeeLoginCredential, IamReadRepository, IamRepository};
use crate::domain::{PermissionCode, TenantId, UserSub};

mod assemblers;
pub mod commands;
pub mod queries;
mod service;
pub use service::{IamService, global_super_admin_effective_permission_code_allowed};
