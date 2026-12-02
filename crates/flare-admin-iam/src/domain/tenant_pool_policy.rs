//! 租户权限池：禁止向下授予平台级 RBAC（租户管理、权限元数据、权限分配）。

/// 不得出现在租户权限池 [`flare_iam_tenant_permissions`] 的权限码及其子码。
pub fn tenant_permission_pool_forbidden_code(code: &str) -> bool {
    let c = code.trim().to_lowercase();
    matches!(
        c.as_str(),
        "admin:rbac:tenants" | "admin:rbac:permissions" | "admin:rbac:assignments"
    ) || c.starts_with("admin:rbac:tenants:")
        || c.starts_with("admin:rbac:permissions:")
        || c.starts_with("admin:rbac:assignments:")
}
