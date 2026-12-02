//! 租户权限池：禁止向下授予平台级 RBAC（租户管理、权限元数据、权限分配）。
//! 产品可在启动时登记额外的平台专属权限码（含其子码），同样不得进入任何租户权限池。

const BUILTIN: [&str; 3] = [
    "admin:rbac:tenants",
    "admin:rbac:permissions",
    "admin:rbac:assignments",
];
static EXTRA: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// Registers product-owned platform-only permission codes (matched exactly or as `code:` prefix). Set once.
pub fn register_tenant_pool_forbidden_codes(codes: &[&str]) {
    let _ = EXTRA.set(codes.iter().map(|c| c.trim().to_lowercase()).collect());
}

/// Every forbidden root code (built-in plus registered), lower-cased, for SQL exclusion lists.
pub fn tenant_pool_forbidden_codes() -> Vec<String> {
    BUILTIN
        .iter()
        .map(|c| c.to_string())
        .chain(EXTRA.get().into_iter().flatten().cloned())
        .collect()
}

/// 不得出现在租户权限池 [`flare_iam_tenant_permissions`] 的权限码及其子码。
pub fn tenant_permission_pool_forbidden_code(code: &str) -> bool {
    let c = code.trim().to_lowercase();
    tenant_pool_forbidden_codes()
        .iter()
        .any(|root| c == *root || c.starts_with(&format!("{root}:")))
}
