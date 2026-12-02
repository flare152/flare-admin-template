use super::*;
/// 路由中间件与 `/me/*` 对齐：全局超级管理员（JWT 无租户）仅允许「租户管理」「权限管理」下的权限码。
pub fn global_super_admin_effective_permission_code_allowed(code: &str) -> bool {
    const GROUP: &str = "admin:rbac";
    const TENANTS: &str = "admin:rbac:tenants";
    const PERMS: &str = "admin:rbac:permissions";

    let c = code.trim();
    if c.starts_with("admin:settings")
        || c == "admin:system"
        || c == "admin:overview"
        || c == "admin:logs"
    {
        return true;
    }
    if c == GROUP {
        return true;
    }
    if c == TENANTS || c.starts_with(concat!("admin:rbac:tenants", ":")) {
        return true;
    }
    if c == PERMS || c.starts_with(concat!("admin:rbac:permissions", ":")) {
        return true;
    }
    const EMP: &str = "admin:rbac:employees";
    if c == EMP || c.starts_with(concat!("admin:rbac:employees", ":")) {
        return true;
    }
    false
}

pub(super) fn filter_permissions_for_global_super_admin(
    mut rows: Vec<PermissionDto>,
) -> Vec<PermissionDto> {
    rows.retain(|p| global_super_admin_effective_permission_code_allowed(&p.code));
    rows
}

pub struct IamService<R: IamRepository> {
    repo: R,
}
impl<R: IamRepository> IamService<R> {
    pub fn new(repo: R) -> Self {
        Self { repo }
    }
    pub fn commands(&self) -> super::commands::rbac::CommandHandler<'_, R> {
        super::commands::rbac::CommandHandler { repo: &self.repo }
    }
    pub fn queries(&self) -> super::queries::rbac::QueryHandler<'_, R> {
        super::queries::rbac::QueryHandler { repo: &self.repo }
    }
}
