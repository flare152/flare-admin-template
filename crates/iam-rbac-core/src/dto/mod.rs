//! 跨边界 DTO：租户 / 角色 / 权限树 / HTTP 路由策略 / 导航等传输结构。
//!
//! 与持久化 schema、管理端 JSON 契约对齐；不含领域校验类型（见 [`crate::domain`]）。

fn default_json_object() -> serde_json::Value {
    serde_json::json!({})
}

/// 管理侧说明类元数据（`settings.tenant_admin`）。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TenantAdminMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// 管理员只读展示信息：来自租户内 `admin/super_admin` 角色绑定或 `flare_iam_tenant_superusers`。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TenantAdminUserDto {
    pub user_sub: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_name: Option<String>,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_active: Option<bool>,
}

/// 租户详情：结构化配置 + 其余扩展键（`settings_extra` 对应库中除三段子对象外的顶层键）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct TenantDto {
    pub id: String,
    pub code: String,
    pub name: String,
    pub is_active: bool,
    #[serde(default)]
    pub tenant_admin: TenantAdminMeta,
    #[serde(default)]
    pub tenant_admin_users: Vec<TenantAdminUserDto>,
    #[serde(default)]
    pub settings_extra: serde_json::Value,
}

/// 创建租户时可选的首个管理员（写入 `flare_iam_employees` 并绑定租户内角色）。
#[derive(Debug, Clone, serde::Deserialize)]
pub struct TenantInitialAdminPayload {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default = "default_json_object")]
    pub attrs: serde_json::Value,
    /// 租户内角色编码，如 `admin`、`super_admin`；默认 `admin`。
    #[serde(default = "default_tenant_admin_role_code")]
    pub role_code: String,
}

fn default_tenant_admin_role_code() -> String {
    "admin".into()
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct TenantCreatePayload {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub tenant_admin: TenantAdminMeta,
    #[serde(default = "default_json_object")]
    pub settings_extra: serde_json::Value,
    #[serde(default)]
    pub initial_admin: Option<TenantInitialAdminPayload>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct TenantUpdatePayload {
    pub code: String,
    pub name: String,
    pub is_active: bool,
    #[serde(default)]
    pub tenant_admin: TenantAdminMeta,
    #[serde(default = "default_json_object")]
    pub settings_extra: serde_json::Value,
}

/// 已哈希的首任管理员，供仓储在同一事务内落库。
#[derive(Debug, Clone)]
pub struct PreparedTenantInitialAdmin {
    pub id: String,
    pub username: String,
    pub password_hash: String,
    pub display_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub attrs: serde_json::Value,
    pub role_code: String,
}

/// 创建租户：结构化配置 + 可选首任管理员（密码已哈希）。
#[derive(Debug, Clone)]
pub struct TenantProvisionInput {
    pub code: String,
    pub name: String,
    pub tenant_admin: TenantAdminMeta,
    pub settings_extra: serde_json::Value,
    pub initial_admin: Option<PreparedTenantInitialAdmin>,
}

/// 员工列表筛选（各字段 AND 组合，单列 ILIKE 模糊匹配）。
#[derive(Debug, Default, Clone)]
pub struct EmployeeListFilter {
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
}

/// RBAC 员工账号（`flare_iam_employees`），JWT `sub` 通常等于 `id`；`attrs` 供应用扩展 JSON。
///
/// 头像 / 手机 / 邮箱为一等列；登录口令仅存哈希，API 仅返回是否已设置（`has_password`），不回传明文或哈希。
#[derive(Debug, Clone, serde::Serialize)]
pub struct EmployeeDto {
    pub id: String,
    pub username: String,
    pub display_name: String,
    /// 归属租户 UUID；平台级账号（如全局超管）为 `None`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// 是否已配置登录密码（不暴露哈希）。
    pub has_password: bool,
    pub is_active: bool,
    #[serde(default)]
    pub attrs: serde_json::Value,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RoleDto {
    pub id: String,
    pub tenant_id: String,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PermissionCodeDto {
    pub code: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ApiResourceDto {
    pub method: String,
    pub path_pattern: String,
    pub priority: i32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PermissionUpsertDto {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub resource_type: Option<String>,
    pub parent_code: Option<String>,
    pub route_name: Option<String>,
    pub route_path: Option<String>,
    pub component_path: Option<String>,
    pub icon: Option<String>,
    pub sort_order: Option<i32>,
    pub visible: Option<bool>,
    pub api_method: Option<String>,
    pub api_path: Option<String>,
    #[serde(default)]
    pub api_resources: Vec<ApiResourceDto>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PermissionDto {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub resource_type: String,
    pub parent_code: Option<String>,
    pub route_name: Option<String>,
    pub route_path: Option<String>,
    pub component_path: Option<String>,
    pub icon: Option<String>,
    pub sort_order: i32,
    pub visible: bool,
    pub api_method: Option<String>,
    pub api_path: Option<String>,
    pub api_resources: Vec<ApiResourceDto>,
}

/// 供管理端「父级权限」树形选择器使用（与 naive-ui TreeSelectOption 的 key / label / children 对齐）
#[derive(Debug, Clone, serde::Serialize)]
pub struct PermissionParentSelectNodeDto {
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<PermissionParentSelectNodeDto>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PermissionTreeNodeDto {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub resource_type: String,
    pub parent_code: Option<String>,
    pub route_name: Option<String>,
    pub route_path: Option<String>,
    pub component_path: Option<String>,
    pub icon: Option<String>,
    pub sort_order: i32,
    pub visible: bool,
    pub api_method: Option<String>,
    pub api_path: Option<String>,
    pub api_resources: Vec<ApiResourceDto>,
    pub children: Vec<PermissionTreeNodeDto>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PermissionPageDto {
    pub items: Vec<PermissionTreeNodeDto>,
    pub total: usize,
    pub page: usize,
    pub page_size: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AdminMenuNodeDto {
    pub key: String,
    pub label: String,
    pub route_name: Option<String>,
    pub route_path: Option<String>,
    pub component_path: Option<String>,
    pub icon: Option<String>,
    pub children: Vec<AdminMenuNodeDto>,
}

/// 管理端导航：仅含菜单树、扁平权限码与首页路由名；按钮/API 权限均在 `permission_codes` 中。
#[derive(Debug, Clone, serde::Serialize)]
pub struct AdminNavigationDto {
    pub menus: Vec<AdminMenuNodeDto>,
    pub permission_codes: Vec<String>,
    pub home_route_name: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct HttpRoutePolicy {
    pub method: String,
    pub path_pattern: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_code: Option<String>,
    pub obj: String,
    pub act: String,
    pub bypass: bool,
    pub priority: i32,
}
