use iam_rbac_core::dto::{ApiResourceDto, EmployeeDto};

#[derive(Debug, serde::Deserialize)]
pub struct RbacCreateRoleBody {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct RbacUpdateRoleBody {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct RbacRolePermsBody {
    pub permission_codes: Vec<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct RbacTenantPermsBody {
    pub permission_codes: Vec<String>,
}

/// 为指定员工分配或移除角色（员工 ID 见路径 `…/employees/{id}/roles`）。
#[derive(Debug, serde::Deserialize)]
pub struct RbacAssignEmployeeRoleBody {
    pub role_id: String,
}

#[derive(Debug, serde::Deserialize)]
pub struct RbacPermissionUpsertBody {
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

#[derive(Debug, serde::Deserialize)]
pub struct RbacRoutePolicyUpsertBody {
    pub method: String,
    pub path_pattern: String,
    /// 绑定 `flare_iam_permissions.id`（UUID）；与角色/租户分配的权限一致时鉴权通过。
    #[serde(default)]
    pub permission_id: Option<String>,
    pub obj: Option<String>,
    pub act: Option<String>,
    pub bypass: bool,
    pub priority: i32,
}

#[derive(Debug, serde::Deserialize)]
pub struct RbacRoutePolicyDeleteQuery {
    pub method: String,
    pub path_pattern: String,
}

#[derive(Debug, serde::Deserialize)]
pub struct RbacPermissionsPageQuery {
    pub page: Option<usize>,
    pub page_size: Option<usize>,
    pub name: Option<String>,
    pub code: Option<String>,
    pub resource_type: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct RbacPermissionParentTreeQuery {
    /// 编辑中的权限编码：从树中移除该节点及子树，避免选自身或后代为父级
    pub exclude: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct RbacEmployeeListQuery {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub tenant_id: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct RbacCreateEmployeeBody {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub attrs: serde_json::Value,
}

#[derive(Debug, serde::Deserialize)]
pub struct RbacUpdateEmployeeBody {
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub is_active: Option<bool>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub attrs: Option<serde_json::Value>,
}

#[derive(Debug, serde::Deserialize)]
pub struct RbacEmployeeLoginBody {
    pub username: String,
    pub password: String,
    /// 租户 `code`（未传则使用 `default` 租户；平台超管忽略）。
    #[serde(default)]
    pub tenant_code: Option<String>,
}

/// POST `…/employees/{id}/password`：传入 `password` 且非空则修改；缺省或空串则重置并返回 `new_password`（一次性明文）。
#[derive(Debug, serde::Deserialize)]
pub struct RbacEmployeePasswordBody {
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct RbacEmployeePasswordResponse {
    pub employee: EmployeeDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_password: Option<String>,
}

/// RBAC 员工登录/续签返回的 access token。
#[derive(Debug, serde::Serialize)]
pub struct RbacEmployeeAuthToken {
    pub access_token: String,
    pub token_type: String,
    pub expires_in: i64,
}
