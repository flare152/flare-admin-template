use async_trait::async_trait;

use crate::dto::{
    EmployeeDto, HttpRoutePolicy, PermissionCodeDto, PermissionDto, PermissionUpsertDto, RoleDto,
    TenantDto, TenantProvisionInput, TenantUpdatePayload,
};
use iam_core::IamCoreError;

/// 仅用于登录校验，不对外序列化。
#[derive(Debug, Clone)]
pub struct EmployeeLoginCredential {
    pub id: String,
    pub username: String,
    pub password_hash: String,
    pub is_active: bool,
    /// `NULL` 表示平台级账号（如全局超管）；否则为归属租户 UUID 文本。
    pub tenant_id: Option<String>,
}

#[async_trait]
pub trait IamRepository: Send + Sync {
    async fn count_tenants(&self) -> Result<i64, IamCoreError>;
    async fn create_tenant(
        &self,
        owner_sub: &str,
        input: TenantProvisionInput,
    ) -> Result<TenantDto, IamCoreError>;
    async fn list_tenants_by_user_sub(
        &self,
        user_sub: &str,
    ) -> Result<Vec<TenantDto>, IamCoreError>;
    async fn list_all_tenants(&self) -> Result<Vec<TenantDto>, IamCoreError>;
    async fn get_tenant(&self, tenant_id: &str) -> Result<Option<TenantDto>, IamCoreError>;
    async fn update_tenant(
        &self,
        tenant_id: &str,
        payload: &TenantUpdatePayload,
    ) -> Result<TenantDto, IamCoreError>;
    async fn delete_tenant(&self, tenant_id: &str) -> Result<(), IamCoreError>;
    async fn grant_tenant_permissions(
        &self,
        tenant_id: &str,
        permission_codes: &[String],
    ) -> Result<(), IamCoreError>;
    async fn list_tenant_permission_codes(
        &self,
        tenant_id: &str,
    ) -> Result<Vec<String>, IamCoreError>;

    async fn create_role(
        &self,
        tenant_id: &str,
        code: &str,
        name: &str,
        description: Option<&str>,
    ) -> Result<RoleDto, IamCoreError>;
    async fn get_role(
        &self,
        tenant_id: &str,
        role_id: &str,
    ) -> Result<Option<RoleDto>, IamCoreError>;
    async fn update_role(
        &self,
        tenant_id: &str,
        role_id: &str,
        code: &str,
        name: &str,
        description: Option<&str>,
    ) -> Result<RoleDto, IamCoreError>;
    async fn delete_role(&self, tenant_id: &str, role_id: &str) -> Result<(), IamCoreError>;
    async fn list_roles(&self, tenant_id: &str) -> Result<Vec<RoleDto>, IamCoreError>;
    async fn grant_role_permissions(
        &self,
        tenant_id: &str,
        role_id: &str,
        permission_codes: &[String],
    ) -> Result<(), IamCoreError>;
    async fn list_role_permission_codes(
        &self,
        tenant_id: &str,
        role_id: &str,
    ) -> Result<Vec<String>, IamCoreError>;
    /// `user_sub` 对应 `iam_user_roles.user_sub`；本仓库管理端为员工时即 `iam_employees.id`。
    async fn assign_user_role(
        &self,
        tenant_id: &str,
        user_sub: &str,
        role_id: &str,
    ) -> Result<(), IamCoreError>;
    async fn remove_user_role(
        &self,
        tenant_id: &str,
        user_sub: &str,
        role_id: &str,
    ) -> Result<(), IamCoreError>;
    async fn list_user_roles(
        &self,
        tenant_id: &str,
        user_sub: &str,
    ) -> Result<Vec<RoleDto>, IamCoreError>;
    async fn list_all_permission_codes(&self) -> Result<Vec<PermissionCodeDto>, IamCoreError>;
    async fn list_permissions(&self) -> Result<Vec<PermissionDto>, IamCoreError>;
    async fn list_permission_roots_page(
        &self,
        page: usize,
        page_size: usize,
        name: Option<&str>,
        code: Option<&str>,
        resource_type: Option<&str>,
    ) -> Result<(Vec<PermissionDto>, i64), IamCoreError>;
    async fn list_permission_children_by_ancestor_codes(
        &self,
        ancestor_codes: &[String],
    ) -> Result<Vec<PermissionDto>, IamCoreError>;
    /// 仅返回 `iam_tenant_permissions` 中已授予租户的权限（用于角色授权树等）。
    async fn list_tenant_pool_permissions(
        &self,
        tenant_id: &str,
    ) -> Result<Vec<PermissionDto>, IamCoreError>;
    async fn list_tenant_pool_permission_roots_page(
        &self,
        tenant_id: &str,
        page: usize,
        page_size: usize,
        keyword: Option<&str>,
        resource_type: Option<&str>,
    ) -> Result<(Vec<PermissionDto>, i64), IamCoreError>;
    async fn list_tenant_pool_permission_children_by_ancestor_codes(
        &self,
        tenant_id: &str,
        ancestor_codes: &[String],
    ) -> Result<Vec<PermissionDto>, IamCoreError>;
    async fn upsert_permission(
        &self,
        input: PermissionUpsertDto,
    ) -> Result<PermissionDto, IamCoreError>;
    async fn delete_permission(&self, code: &str) -> Result<(), IamCoreError>;
    async fn resolve_user_permissions(
        &self,
        tenant_id: &str,
        user_sub: &str,
    ) -> Result<Vec<String>, IamCoreError>;
    async fn resolve_user_permission_resources(
        &self,
        tenant_id: &str,
        user_sub: &str,
    ) -> Result<Vec<PermissionDto>, IamCoreError>;
    async fn user_has_permission(
        &self,
        tenant_id: &str,
        user_sub: &str,
        permission_code: &str,
    ) -> Result<bool, IamCoreError>;
    async fn list_http_route_policies(&self) -> Result<Vec<HttpRoutePolicy>, IamCoreError>;
    async fn upsert_http_route_policy(
        &self,
        method: &str,
        path_pattern: &str,
        permission_id: Option<&str>,
        obj: Option<&str>,
        act: Option<&str>,
        bypass: bool,
        priority: i32,
    ) -> Result<HttpRoutePolicy, IamCoreError>;
    async fn delete_http_route_policy(
        &self,
        method: &str,
        path_pattern: &str,
    ) -> Result<(), IamCoreError>;

    // --- 员工账号（iam_employees）：CRUD + 登录凭据 ---

    async fn list_employees(
        &self,
        limit: i64,
        offset: i64,
        filter: &crate::dto::EmployeeListFilter,
        tenant_id: Option<&str>,
    ) -> Result<Vec<EmployeeDto>, IamCoreError>;

    async fn get_employee(
        &self,
        id: &str,
        tenant_id: Option<&str>,
    ) -> Result<Option<EmployeeDto>, IamCoreError>;

    async fn create_employee(
        &self,
        tenant_id: &str,
        id: &str,
        username: &str,
        password_hash: &str,
        display_name: &str,
        avatar: Option<&str>,
        phone: Option<&str>,
        email: Option<&str>,
        attrs: &serde_json::Value,
    ) -> Result<EmployeeDto, IamCoreError>;

    async fn update_employee(
        &self,
        id: &str,
        display_name: Option<&str>,
        password_hash: Option<&str>,
        is_active: Option<bool>,
        avatar: Option<&str>,
        phone: Option<&str>,
        email: Option<&str>,
        attrs: Option<&serde_json::Value>,
    ) -> Result<Option<EmployeeDto>, IamCoreError>;

    async fn delete_employee(&self, id: &str, tenant_id: &str) -> Result<(), IamCoreError>;

    async fn resolve_login_tenant_id_for_employee(
        &self,
        tenant_code: Option<&str>,
    ) -> Result<String, IamCoreError>;

    async fn find_employee_login_credential(
        &self,
        username: &str,
        tenant_id: Option<&str>,
        global_super_admin_only: bool,
    ) -> Result<Option<EmployeeLoginCredential>, IamCoreError>;

    /// 按用户名查找**租户内**员工登录凭证（`tenant_id IS NOT NULL`）。
    /// - 0 行：`Ok(None)`
    /// - 1 行：`Ok(Some)`
    /// - 多行：用户名在不同租户重复，`Err(Validation)`，应要求调用方传 `tenant_code`
    async fn find_tenanted_employee_login_by_username(
        &self,
        username: &str,
    ) -> Result<Option<EmployeeLoginCredential>, IamCoreError>;
}
