//! PostgreSQL + SQLx 的 [`iam_rbac_core::domain::repository::IamRepository`] 实现与子模块。
//!
//! - [`bootstrap`]：内置角色种子等常量。
//! - [`policies`]：启动时加载 HTTP 路由策略（对外经 crate 根 [`crate::load_http_route_policies`]）。

mod employees;
mod helpers;
mod permissions;
pub(crate) mod policies;
mod roles;
mod tenants;
mod users;

use std::sync::Arc;

use async_trait::async_trait;
use iam_core::IamCoreError;
use iam_rbac_core::PermissionCache;
use iam_rbac_core::domain::repository::{
    EmployeeLoginCredential, IamReadRepository, IamWriteRepository,
};
use iam_rbac_core::dto::{
    EmployeeDto, HttpRoutePolicy, PermissionCodeDto, PermissionDto, PermissionUpsertDto, RoleDto,
    TenantDto, TenantProvisionInput, TenantUpdatePayload,
};
use sqlx::PgPool;

pub struct SqlxIamRepository<C: PermissionCache> {
    pool: PgPool,
    cache: Arc<C>,
}

impl<C: PermissionCache> SqlxIamRepository<C> {
    /// SQLx 仓储实现：将 core 的仓储接口落到 PostgreSQL + 缓存。
    pub fn new(pool: PgPool, cache: Arc<C>) -> Self {
        Self { pool, cache }
    }

    pub(crate) fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub(crate) fn cache(&self) -> &Arc<C> {
        &self.cache
    }
}

#[async_trait]
impl<C: PermissionCache> IamReadRepository for SqlxIamRepository<C> {
    async fn count_tenants(&self) -> Result<i64, IamCoreError> {
        tenants::count_tenants(self).await
    }
    async fn list_tenants_by_user_sub(
        &self,
        user_sub: &str,
    ) -> Result<Vec<TenantDto>, IamCoreError> {
        tenants::list_tenants_by_user_sub(self, user_sub).await
    }
    async fn list_all_tenants(&self) -> Result<Vec<TenantDto>, IamCoreError> {
        tenants::list_all_tenants(self).await
    }
    async fn get_tenant(&self, tenant_id: &str) -> Result<Option<TenantDto>, IamCoreError> {
        tenants::get_tenant(self, tenant_id).await
    }
    async fn list_tenant_permission_codes(
        &self,
        tenant_id: &str,
    ) -> Result<Vec<String>, IamCoreError> {
        tenants::list_tenant_permission_codes(self, tenant_id).await
    }
    async fn get_role(
        &self,
        tenant_id: &str,
        role_id: &str,
    ) -> Result<Option<RoleDto>, IamCoreError> {
        roles::get_role(self, tenant_id, role_id).await
    }
    async fn list_roles(&self, tenant_id: &str) -> Result<Vec<RoleDto>, IamCoreError> {
        roles::list_roles(self, tenant_id).await
    }
    async fn list_role_permission_codes(
        &self,
        tenant_id: &str,
        role_id: &str,
    ) -> Result<Vec<String>, IamCoreError> {
        roles::list_role_permission_codes(self, tenant_id, role_id).await
    }
    async fn list_user_roles(
        &self,
        tenant_id: &str,
        user_sub: &str,
    ) -> Result<Vec<RoleDto>, IamCoreError> {
        users::list_user_roles(self, tenant_id, user_sub).await
    }
    async fn list_all_permission_codes(&self) -> Result<Vec<PermissionCodeDto>, IamCoreError> {
        permissions::list_all_permission_codes(self).await
    }
    async fn list_permissions(&self) -> Result<Vec<PermissionDto>, IamCoreError> {
        permissions::list_permissions(self).await
    }
    async fn list_permission_roots_page(
        &self,
        page: usize,
        page_size: usize,
        name: Option<&str>,
        code: Option<&str>,
        resource_type: Option<&str>,
    ) -> Result<(Vec<PermissionDto>, i64), IamCoreError> {
        permissions::list_permission_roots_page(self, page, page_size, name, code, resource_type)
            .await
    }
    async fn list_permission_children_by_ancestor_codes(
        &self,
        ancestor_codes: &[String],
    ) -> Result<Vec<PermissionDto>, IamCoreError> {
        permissions::list_permission_children_by_ancestor_codes(self, ancestor_codes).await
    }
    async fn list_tenant_pool_permissions(
        &self,
        tenant_id: &str,
    ) -> Result<Vec<PermissionDto>, IamCoreError> {
        permissions::list_tenant_pool_permissions(self, tenant_id).await
    }
    async fn list_tenant_pool_permission_roots_page(
        &self,
        tenant_id: &str,
        page: usize,
        page_size: usize,
        keyword: Option<&str>,
        resource_type: Option<&str>,
    ) -> Result<(Vec<PermissionDto>, i64), IamCoreError> {
        permissions::list_tenant_pool_permission_roots_page(
            self,
            tenant_id,
            page,
            page_size,
            keyword,
            resource_type,
        )
        .await
    }
    async fn list_tenant_pool_permission_children_by_ancestor_codes(
        &self,
        tenant_id: &str,
        ancestor_codes: &[String],
    ) -> Result<Vec<PermissionDto>, IamCoreError> {
        permissions::list_tenant_pool_permission_children_by_ancestor_codes(
            self,
            tenant_id,
            ancestor_codes,
        )
        .await
    }
    async fn resolve_user_permissions(
        &self,
        tenant_id: &str,
        user_sub: &str,
    ) -> Result<Vec<String>, IamCoreError> {
        users::resolve_user_permissions(self, tenant_id, user_sub).await
    }
    async fn resolve_user_permission_resources(
        &self,
        tenant_id: &str,
        user_sub: &str,
    ) -> Result<Vec<PermissionDto>, IamCoreError> {
        users::resolve_user_permission_resources(self, tenant_id, user_sub).await
    }
    async fn user_has_permission(
        &self,
        tenant_id: &str,
        user_sub: &str,
        permission_code: &str,
    ) -> Result<bool, IamCoreError> {
        users::user_has_permission(self, tenant_id, user_sub, permission_code).await
    }
    async fn list_http_route_policies(&self) -> Result<Vec<HttpRoutePolicy>, IamCoreError> {
        policies::list_http_route_policies(self).await
    }
    async fn list_employees(
        &self,
        limit: i64,
        offset: i64,
        filter: &iam_rbac_core::dto::EmployeeListFilter,
        tenant_id: Option<&str>,
    ) -> Result<Vec<EmployeeDto>, IamCoreError> {
        employees::list_employees(self, limit, offset, filter, tenant_id).await
    }
    async fn get_employee(
        &self,
        id: &str,
        tenant_id: Option<&str>,
    ) -> Result<Option<EmployeeDto>, IamCoreError> {
        employees::get_employee(self, id, tenant_id).await
    }
    async fn resolve_login_tenant_id_for_employee(
        &self,
        tenant_code: Option<&str>,
    ) -> Result<String, IamCoreError> {
        employees::resolve_login_tenant_id_for_employee(self, tenant_code).await
    }
    async fn find_employee_login_credential(
        &self,
        username: &str,
        tenant_id: Option<&str>,
        global_super_admin_only: bool,
    ) -> Result<Option<EmployeeLoginCredential>, IamCoreError> {
        employees::find_employee_login_credential(
            self,
            username,
            tenant_id,
            global_super_admin_only,
        )
        .await
    }
    async fn find_tenanted_employee_login_by_username(
        &self,
        username: &str,
    ) -> Result<Option<EmployeeLoginCredential>, IamCoreError> {
        employees::find_tenanted_employee_login_by_username(self, username).await
    }
}
#[async_trait]
impl<C: PermissionCache> IamWriteRepository for SqlxIamRepository<C> {
    async fn create_tenant(
        &self,
        owner_sub: &str,
        input: TenantProvisionInput,
    ) -> Result<TenantDto, IamCoreError> {
        tenants::create_tenant(self, owner_sub, input).await
    }
    async fn update_tenant(
        &self,
        tenant_id: &str,
        payload: &TenantUpdatePayload,
    ) -> Result<TenantDto, IamCoreError> {
        tenants::update_tenant(self, tenant_id, payload).await
    }
    async fn delete_tenant(&self, tenant_id: &str) -> Result<(), IamCoreError> {
        tenants::delete_tenant(self, tenant_id).await
    }
    async fn grant_tenant_permissions(
        &self,
        tenant_id: &str,
        permission_codes: &[String],
    ) -> Result<(), IamCoreError> {
        tenants::grant_tenant_permissions(self, tenant_id, permission_codes).await
    }
    async fn create_role(
        &self,
        tenant_id: &str,
        code: &str,
        name: &str,
        description: Option<&str>,
    ) -> Result<RoleDto, IamCoreError> {
        roles::create_role(self, tenant_id, code, name, description).await
    }
    async fn update_role(
        &self,
        tenant_id: &str,
        role_id: &str,
        code: &str,
        name: &str,
        description: Option<&str>,
    ) -> Result<RoleDto, IamCoreError> {
        roles::update_role(self, tenant_id, role_id, code, name, description).await
    }
    async fn delete_role(&self, tenant_id: &str, role_id: &str) -> Result<(), IamCoreError> {
        roles::delete_role(self, tenant_id, role_id).await
    }
    async fn grant_role_permissions(
        &self,
        tenant_id: &str,
        role_id: &str,
        permission_codes: &[String],
    ) -> Result<(), IamCoreError> {
        roles::grant_role_permissions(self, tenant_id, role_id, permission_codes).await
    }
    async fn assign_user_role(
        &self,
        tenant_id: &str,
        user_sub: &str,
        role_id: &str,
    ) -> Result<(), IamCoreError> {
        users::assign_user_role(self, tenant_id, user_sub, role_id).await
    }
    async fn remove_user_role(
        &self,
        tenant_id: &str,
        user_sub: &str,
        role_id: &str,
    ) -> Result<(), IamCoreError> {
        users::remove_user_role(self, tenant_id, user_sub, role_id).await
    }
    async fn upsert_permission(
        &self,
        input: PermissionUpsertDto,
    ) -> Result<PermissionDto, IamCoreError> {
        permissions::upsert_permission(self, input).await
    }
    async fn delete_permission(&self, code: &str) -> Result<(), IamCoreError> {
        permissions::delete_permission(self, code).await
    }
    async fn upsert_http_route_policy(
        &self,
        method: &str,
        path_pattern: &str,
        permission_id: Option<&str>,
        obj: Option<&str>,
        act: Option<&str>,
        bypass: bool,
        priority: i32,
    ) -> Result<HttpRoutePolicy, IamCoreError> {
        policies::upsert_http_route_policy(
            self,
            method,
            path_pattern,
            permission_id,
            obj,
            act,
            bypass,
            priority,
        )
        .await
    }
    async fn delete_http_route_policy(
        &self,
        method: &str,
        path_pattern: &str,
    ) -> Result<(), IamCoreError> {
        policies::delete_http_route_policy(self, method, path_pattern).await
    }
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
    ) -> Result<EmployeeDto, IamCoreError> {
        employees::create_employee(
            self,
            tenant_id,
            id,
            username,
            password_hash,
            display_name,
            avatar,
            phone,
            email,
            attrs,
        )
        .await
    }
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
    ) -> Result<Option<EmployeeDto>, IamCoreError> {
        employees::update_employee(
            self,
            id,
            display_name,
            password_hash,
            is_active,
            avatar,
            phone,
            email,
            attrs,
        )
        .await
    }
    async fn delete_employee(&self, id: &str, tenant_id: &str) -> Result<(), IamCoreError> {
        employees::delete_employee(self, id, tenant_id).await
    }
}

pub use helpers::user_perm_cache_key;
pub use policies::load_http_route_policies;
