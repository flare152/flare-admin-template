//! 租户权限池：禁止向下授予平台级 RBAC（租户管理、权限元数据、权限分配）。
//! 产品自己的平台专属码由宿主权限目录的 `platform_only_roots` 声明（经 `IamHost` 注入）。

const BUILTIN: [&str; 3] = [
    "admin:rbac:tenants",
    "admin:rbac:permissions",
    "admin:rbac:assignments",
];

/// 不得出现在租户权限池 [`flare_iam_tenant_permissions`] 的 IAM 自有权限码及其子码。
pub fn tenant_permission_pool_forbidden_code(code: &str) -> bool {
    let c = code.trim().to_lowercase();
    BUILTIN
        .iter()
        .any(|root| c == *root || c.starts_with(&format!("{root}:")))
}
