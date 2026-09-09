use super::assemblers;
use crate::domain::repository::{EmployeeLoginCredential, IamRepository};
use crate::domain::{PermissionCode, TenantId, UserSub};
use crate::dto::{
    AdminNavigationDto, EmployeeDto, HttpRoutePolicy, PermissionCodeDto, PermissionDto,
    PermissionPageDto, PermissionParentSelectNodeDto, PermissionUpsertDto,
    PreparedTenantInitialAdmin, RoleDto, TenantCreatePayload, TenantDto, TenantInitialAdminPayload,
    TenantProvisionInput, TenantUpdatePayload,
};
use iam_core::IamCoreError;

/// 路由中间件与 `/me/*` 对齐：全局超级管理员（JWT 无租户）仅允许「租户管理」「权限管理」下的权限码。
pub fn global_super_admin_effective_permission_code_allowed(code: &str) -> bool {
    const GROUP: &str = "admin:rbac";
    const TENANTS: &str = "admin:rbac:tenants";
    const PERMS: &str = "admin:rbac:permissions";

    let c = code.trim();
    if c == "admin:overview" || c == "admin:logs" {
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

fn filter_permissions_for_global_super_admin(mut rows: Vec<PermissionDto>) -> Vec<PermissionDto> {
    rows.retain(|p| global_super_admin_effective_permission_code_allowed(&p.code));
    rows
}

pub struct IamService<R: IamRepository> {
    repo: R,
}

impl<R: IamRepository> IamService<R> {
    /// 应用服务层：封装 RBAC 用例编排与基础入参校验。
    pub fn new(repo: R) -> Self {
        Self { repo }
    }

    pub async fn count_tenants(&self) -> Result<i64, IamCoreError> {
        self.repo.count_tenants().await
    }

    pub async fn create_tenant(
        &self,
        owner_sub: &str,
        payload: TenantCreatePayload,
    ) -> Result<TenantDto, IamCoreError> {
        let owner = UserSub::parse(owner_sub)?;
        if !payload.settings_extra.is_object() {
            return Err(IamCoreError::Validation(
                "settings_extra must be a JSON object".into(),
            ));
        }
        let initial_admin = if let Some(a) = payload.initial_admin {
            Some(Self::prepare_tenant_initial_admin(a)?)
        } else {
            None
        };
        let input = TenantProvisionInput {
            code: payload.code,
            name: payload.name,
            tenant_admin: payload.tenant_admin,
            settings_extra: payload.settings_extra,
            initial_admin,
        };
        self.repo.create_tenant(owner.as_str(), input).await
    }

    fn prepare_tenant_initial_admin(
        a: TenantInitialAdminPayload,
    ) -> Result<PreparedTenantInitialAdmin, IamCoreError> {
        let username = a.username.trim();
        let password = a.password.trim();
        if username.is_empty() || password.is_empty() {
            return Err(IamCoreError::Validation(
                "initial_admin username and password required".into(),
            ));
        }
        if !a.attrs.is_object() {
            return Err(IamCoreError::Validation(
                "initial_admin.attrs must be a JSON object".into(),
            ));
        }
        let display_name = a
            .display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(username)
            .to_string();
        let role_code = a.role_code.trim();
        let role_code = if role_code.is_empty() {
            "admin".to_string()
        } else {
            role_code.to_string()
        };
        let hash = iam_core::hash_password(password)?;
        Ok(PreparedTenantInitialAdmin {
            id: iam_core::global_next_id_string(),
            username: username.to_string(),
            password_hash: hash,
            display_name,
            phone: a
                .phone
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from),
            email: a
                .email
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from),
            attrs: a.attrs,
            role_code,
        })
    }

    pub async fn list_tenants_by_user_sub(
        &self,
        user_sub: &str,
    ) -> Result<Vec<TenantDto>, IamCoreError> {
        let user = UserSub::parse(user_sub)?;
        self.repo.list_tenants_by_user_sub(user.as_str()).await
    }

    pub async fn list_all_tenants(&self) -> Result<Vec<TenantDto>, IamCoreError> {
        self.repo.list_all_tenants().await
    }

    pub async fn get_tenant(&self, tenant_id: &str) -> Result<Option<TenantDto>, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo.get_tenant(tenant.as_str()).await
    }

    pub async fn update_tenant(
        &self,
        tenant_id: &str,
        payload: &TenantUpdatePayload,
    ) -> Result<TenantDto, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        if !payload.settings_extra.is_object() {
            return Err(IamCoreError::Validation(
                "settings_extra must be a JSON object".into(),
            ));
        }
        self.repo.update_tenant(tenant.as_str(), payload).await
    }

    pub async fn delete_tenant(&self, tenant_id: &str) -> Result<(), IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo.delete_tenant(tenant.as_str()).await
    }

    pub async fn grant_tenant_permissions(
        &self,
        tenant_id: &str,
        permission_codes: &[String],
    ) -> Result<(), IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo
            .grant_tenant_permissions(tenant.as_str(), permission_codes)
            .await
    }

    pub async fn list_tenant_permission_codes(
        &self,
        tenant_id: &str,
    ) -> Result<Vec<String>, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo
            .list_tenant_permission_codes(tenant.as_str())
            .await
    }

    pub async fn create_role(
        &self,
        tenant_id: &str,
        code: &str,
        name: &str,
        description: Option<&str>,
    ) -> Result<RoleDto, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo
            .create_role(tenant.as_str(), code, name, description)
            .await
    }

    pub async fn get_role(
        &self,
        tenant_id: &str,
        role_id: &str,
    ) -> Result<Option<RoleDto>, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo.get_role(tenant.as_str(), role_id).await
    }

    pub async fn update_role(
        &self,
        tenant_id: &str,
        role_id: &str,
        code: &str,
        name: &str,
        description: Option<&str>,
    ) -> Result<RoleDto, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo
            .update_role(tenant.as_str(), role_id, code, name, description)
            .await
    }

    pub async fn delete_role(&self, tenant_id: &str, role_id: &str) -> Result<(), IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo.delete_role(tenant.as_str(), role_id).await
    }

    pub async fn list_roles(&self, tenant_id: &str) -> Result<Vec<RoleDto>, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo.list_roles(tenant.as_str()).await
    }

    pub async fn grant_role_permissions(
        &self,
        tenant_id: &str,
        role_id: &str,
        permission_codes: &[String],
    ) -> Result<(), IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo
            .grant_role_permissions(tenant.as_str(), role_id, permission_codes)
            .await
    }

    pub async fn list_role_permission_codes(
        &self,
        tenant_id: &str,
        role_id: &str,
    ) -> Result<Vec<String>, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo
            .list_role_permission_codes(tenant.as_str(), role_id)
            .await
    }

    /// 将租户内角色绑定到主体。管理端员工场景下 `user_sub` 为 `iam_employees.id`（与 JWT `sub` 一致）。
    pub async fn assign_user_role(
        &self,
        tenant_id: &str,
        user_sub: &str,
        role_id: &str,
    ) -> Result<(), IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        let user = UserSub::parse(user_sub)?;
        self.repo
            .assign_user_role(tenant.as_str(), user.as_str(), role_id)
            .await
    }

    /// 解除 [`Self::assign_user_role`] 的绑定。
    pub async fn remove_user_role(
        &self,
        tenant_id: &str,
        user_sub: &str,
        role_id: &str,
    ) -> Result<(), IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        let user = UserSub::parse(user_sub)?;
        self.repo
            .remove_user_role(tenant.as_str(), user.as_str(), role_id)
            .await
    }

    /// 列出某主体在租户下的角色（员工场景同 [`Self::assign_user_role`]）。
    pub async fn list_user_roles(
        &self,
        tenant_id: &str,
        user_sub: &str,
    ) -> Result<Vec<RoleDto>, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        let user = UserSub::parse(user_sub)?;
        self.repo
            .list_user_roles(tenant.as_str(), user.as_str())
            .await
    }

    pub async fn list_all_permission_codes(&self) -> Result<Vec<PermissionCodeDto>, IamCoreError> {
        self.repo.list_all_permission_codes().await
    }

    pub async fn list_permissions(&self) -> Result<Vec<PermissionDto>, IamCoreError> {
        self.repo.list_permissions().await
    }

    /// 父级权限树形选择数据；`exclude_code` 为当前编辑的权限编码时，排除该节点及子树，避免成环。
    pub async fn list_permissions_parent_select_tree(
        &self,
        exclude_code: Option<&str>,
    ) -> Result<Vec<PermissionParentSelectNodeDto>, IamCoreError> {
        let rows = self.repo.list_permissions().await?;
        let mut tree = assemblers::to_permission_tree(rows);
        if let Some(ex) = exclude_code.map(str::trim).filter(|s| !s.is_empty()) {
            tree = assemblers::remove_subtree_by_code(tree, ex);
        }
        Ok(assemblers::permission_tree_to_parent_select(tree))
    }

    pub async fn list_permission_roots_page(
        &self,
        page: usize,
        page_size: usize,
        name: Option<&str>,
        code: Option<&str>,
        resource_type: Option<&str>,
    ) -> Result<(Vec<PermissionDto>, i64), IamCoreError> {
        self.repo
            .list_permission_roots_page(page, page_size, name, code, resource_type)
            .await
    }

    pub async fn list_permission_children_by_ancestor_codes(
        &self,
        ancestor_codes: &[String],
    ) -> Result<Vec<PermissionDto>, IamCoreError> {
        self.repo
            .list_permission_children_by_ancestor_codes(ancestor_codes)
            .await
    }

    pub async fn list_permissions_page_tree(
        &self,
        page: usize,
        page_size: usize,
        name: Option<&str>,
        code: Option<&str>,
        resource_type: Option<&str>,
    ) -> Result<PermissionPageDto, IamCoreError> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let (roots, total) = self
            .repo
            .list_permission_roots_page(page, page_size, name, code, resource_type)
            .await?;
        let root_codes = roots.iter().map(|x| x.code.clone()).collect::<Vec<_>>();
        let descendants = self
            .repo
            .list_permission_children_by_ancestor_codes(&root_codes)
            .await?;
        let mut flat_rows = roots;
        flat_rows.extend(descendants);
        let items = assemblers::to_permission_tree(flat_rows);
        Ok(PermissionPageDto {
            items,
            total: total.max(0) as usize,
            page,
            page_size,
        })
    }

    /// 分页权限树，仅包含已授予租户的权限池（用于角色授权等）。
    pub async fn list_tenant_pool_permissions_page_tree(
        &self,
        tenant_id: &str,
        page: usize,
        page_size: usize,
        keyword: Option<&str>,
        resource_type: Option<&str>,
    ) -> Result<PermissionPageDto, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let (roots, total) = self
            .repo
            .list_tenant_pool_permission_roots_page(
                tenant.as_str(),
                page,
                page_size,
                keyword,
                resource_type,
            )
            .await?;
        let root_codes = roots.iter().map(|x| x.code.clone()).collect::<Vec<_>>();
        let descendants = self
            .repo
            .list_tenant_pool_permission_children_by_ancestor_codes(tenant.as_str(), &root_codes)
            .await?;
        let mut flat_rows = roots;
        flat_rows.extend(descendants);
        let items = assemblers::to_permission_tree(flat_rows);
        Ok(PermissionPageDto {
            items,
            total: total.max(0) as usize,
            page,
            page_size,
        })
    }

    /// 租户权限池全量列表（扁平，含 `api_resources`）。
    pub async fn list_tenant_pool_permissions(
        &self,
        tenant_id: &str,
    ) -> Result<Vec<PermissionDto>, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo
            .list_tenant_pool_permissions(tenant.as_str())
            .await
    }

    pub async fn upsert_permission(
        &self,
        mut input: PermissionUpsertDto,
    ) -> Result<PermissionDto, IamCoreError> {
        let c = input.code.trim();
        if c.is_empty() {
            return Err(IamCoreError::Validation("permission code required".into()));
        }
        input.code = c.to_string();
        if input.name.trim().is_empty() {
            return Err(IamCoreError::Validation("permission name required".into()));
        }
        self.repo.upsert_permission(input).await
    }

    pub async fn delete_permission(&self, code: &str) -> Result<(), IamCoreError> {
        let c = code.trim();
        if c.is_empty() {
            return Err(IamCoreError::Validation("permission code required".into()));
        }
        self.repo.delete_permission(c).await
    }

    /// 解析租户内主体的扁平权限码集合（员工场景 `user_sub` 同 [`Self::assign_user_role`]）。
    pub async fn resolve_user_permissions(
        &self,
        tenant_id: &str,
        user_sub: &str,
    ) -> Result<Vec<String>, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        let user = UserSub::parse(user_sub)?;
        self.repo
            .resolve_user_permissions(tenant.as_str(), user.as_str())
            .await
    }

    pub async fn resolve_user_permission_resources(
        &self,
        tenant_id: &str,
        user_sub: &str,
    ) -> Result<Vec<PermissionDto>, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        let user = UserSub::parse(user_sub)?;
        self.repo
            .resolve_user_permission_resources(tenant.as_str(), user.as_str())
            .await
    }

    pub async fn resolve_user_navigation(
        &self,
        tenant_id: Option<&str>,
        user_sub: &str,
    ) -> Result<AdminNavigationDto, IamCoreError> {
        let user = UserSub::parse(user_sub)?;
        let resources = if let Some(tenant_id) = tenant_id {
            let tenant = TenantId::parse(tenant_id)?;
            self.repo
                .resolve_user_permission_resources(tenant.as_str(), user.as_str())
                .await?
        } else {
            let tenants = self.repo.list_tenants_by_user_sub(user.as_str()).await?;
            if tenants.len() == 1 {
                self.repo
                    .resolve_user_permission_resources(tenants[0].id.as_str(), user.as_str())
                    .await?
            } else {
                vec![assemblers::bootstrap_navigation_permission()]
            }
        };
        Ok(assemblers::build_navigation(resources))
    }

    /// 全局超级管理员（JWT `role = super_admin` 且无租户）：仅 **权限管理**、**租户管理** 菜单及其下全部按钮/API 等权限码；侧栏为 `admin:rbac` 分组 + 上述两菜单。
    pub async fn resolve_global_super_admin_navigation(
        &self,
    ) -> Result<AdminNavigationDto, IamCoreError> {
        let rows = self.list_permissions().await?;
        let resources = filter_permissions_for_global_super_admin(rows);
        Ok(assemblers::build_navigation(resources))
    }

    /// 与 [`Self::resolve_global_super_admin_navigation`] 的 `permission_codes` 一致（扁平、排序去重）。
    pub async fn resolve_global_super_admin_permission_codes(
        &self,
    ) -> Result<Vec<String>, IamCoreError> {
        let rows = self.list_permissions().await?;
        let filtered = filter_permissions_for_global_super_admin(rows);
        let mut out: Vec<String> = filtered.into_iter().map(|p| p.code).collect();
        out.sort();
        out.dedup();
        Ok(out)
    }

    /// 当前租户下是否具备 `super_admin` 角色（与 `iam_roles.code` 一致）。
    pub async fn user_is_super_admin(
        &self,
        tenant_id: &str,
        user_sub: &str,
    ) -> Result<bool, IamCoreError> {
        const SUPER_ADMIN: &str = "super_admin";
        let roles = self.list_user_roles(tenant_id, user_sub).await?;
        Ok(roles.iter().any(|r| r.code == SUPER_ADMIN))
    }

    pub async fn ensure_permission(
        &self,
        tenant_id: &str,
        user_sub: &str,
        obj: &str,
        act: &str,
    ) -> Result<(), IamCoreError> {
        // 将资源+动作转换为统一权限码，并委托仓储层做最终判定。
        let tenant = TenantId::parse(tenant_id)?;
        let user = UserSub::parse(user_sub)?;
        let code = PermissionCode::from_obj_act(obj, act)?;
        let allowed = self
            .repo
            .user_has_permission(tenant.as_str(), user.as_str(), code.as_str())
            .await?;
        if allowed {
            Ok(())
        } else {
            Err(IamCoreError::Validation("permission denied".into()))
        }
    }

    pub async fn ensure_permission_by_code(
        &self,
        tenant_id: &str,
        user_sub: &str,
        permission_code: &str,
    ) -> Result<(), IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        let user = UserSub::parse(user_sub)?;
        let code = permission_code.trim();
        if code.is_empty() {
            return Err(IamCoreError::Validation("permission code required".into()));
        }
        let allowed = self
            .repo
            .user_has_permission(tenant.as_str(), user.as_str(), code)
            .await?;
        if allowed {
            Ok(())
        } else {
            Err(IamCoreError::Validation("permission denied".into()))
        }
    }

    pub async fn list_http_route_policies(&self) -> Result<Vec<HttpRoutePolicy>, IamCoreError> {
        self.repo.list_http_route_policies().await
    }

    pub async fn upsert_http_route_policy(
        &self,
        method: &str,
        path_pattern: &str,
        permission_id: Option<&str>,
        obj: Option<&str>,
        act: Option<&str>,
        bypass: bool,
        priority: i32,
    ) -> Result<HttpRoutePolicy, IamCoreError> {
        let method = method.trim().to_uppercase();
        if method.is_empty() {
            return Err(IamCoreError::Validation("method required".into()));
        }
        let path = path_pattern.trim();
        if path.is_empty() {
            return Err(IamCoreError::Validation("path_pattern required".into()));
        }
        let pid = permission_id.map(str::trim).filter(|s| !s.is_empty());
        if !bypass && pid.is_none() {
            let obj = obj.unwrap_or("").trim();
            let act = act.unwrap_or("").trim();
            let _ = PermissionCode::from_obj_act(obj, act)?;
        }
        self.repo
            .upsert_http_route_policy(&method, path, pid, obj, act, bypass, priority)
            .await
    }

    pub async fn delete_http_route_policy(
        &self,
        method: &str,
        path_pattern: &str,
    ) -> Result<(), IamCoreError> {
        let method = method.trim().to_uppercase();
        if method.is_empty() {
            return Err(IamCoreError::Validation("method required".into()));
        }
        let path = path_pattern.trim();
        if path.is_empty() {
            return Err(IamCoreError::Validation("path_pattern required".into()));
        }
        self.repo.delete_http_route_policy(&method, path).await
    }

    // --- 员工账号（iam_employees）---

    pub async fn list_employees(
        &self,
        limit: i64,
        offset: i64,
        filter: &crate::dto::EmployeeListFilter,
        tenant_id: Option<&str>,
    ) -> Result<Vec<EmployeeDto>, IamCoreError> {
        let tid = match tenant_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(t) => Some(TenantId::parse(t)?),
            None => None,
        };
        self.repo
            .list_employees(limit, offset, filter, tid.as_ref().map(|x| x.as_str()))
            .await
    }

    pub async fn get_employee(
        &self,
        id: &str,
        tenant_id: Option<&str>,
    ) -> Result<Option<EmployeeDto>, IamCoreError> {
        let tid = match tenant_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(t) => Some(TenantId::parse(t)?),
            None => None,
        };
        self.repo
            .get_employee(id.trim(), tid.as_ref().map(|x| x.as_str()))
            .await
    }

    pub async fn create_employee(
        &self,
        tenant_id: &str,
        username: &str,
        password: &str,
        display_name: Option<&str>,
        avatar: Option<&str>,
        phone: Option<&str>,
        email: Option<&str>,
        attrs: &serde_json::Value,
    ) -> Result<EmployeeDto, IamCoreError> {
        let tid = TenantId::parse(tenant_id)?;
        let username = username.trim();
        let password = password.trim();
        if username.is_empty() || password.is_empty() {
            return Err(IamCoreError::Validation(
                "username and password required".into(),
            ));
        }
        if !attrs.is_object() {
            return Err(IamCoreError::Validation(
                "attrs must be a JSON object".into(),
            ));
        }
        let display = display_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(username)
            .to_string();
        let hash = iam_core::hash_password(password)?;
        let id = iam_core::global_next_id_string();
        self.repo
            .create_employee(
                tid.as_str(),
                &id,
                username,
                &hash,
                &display,
                avatar.map(str::trim).filter(|s| !s.is_empty()),
                phone.map(str::trim).filter(|s| !s.is_empty()),
                email.map(str::trim).filter(|s| !s.is_empty()),
                attrs,
            )
            .await
    }

    pub async fn update_employee(
        &self,
        id: &str,
        display_name: Option<&str>,
        password: Option<&str>,
        is_active: Option<bool>,
        avatar: Option<&str>,
        phone: Option<&str>,
        email: Option<&str>,
        attrs: Option<&serde_json::Value>,
    ) -> Result<EmployeeDto, IamCoreError> {
        if let Some(a) = attrs
            && !a.is_object()
        {
            return Err(IamCoreError::Validation(
                "attrs must be a JSON object".into(),
            ));
        }
        let pwd_hash = if let Some(p) = password {
            let t = p.trim();
            if t.is_empty() {
                None
            } else {
                Some(iam_core::hash_password(t)?)
            }
        } else {
            None
        };
        let display = display_name.map(str::trim).filter(|s| !s.is_empty());
        self.repo
            .update_employee(
                id.trim(),
                display,
                pwd_hash.as_deref(),
                is_active,
                avatar.map(str::trim),
                phone.map(str::trim),
                email.map(str::trim),
                attrs,
            )
            .await?
            .ok_or_else(|| IamCoreError::Validation("employee not found".into()))
    }

    fn generate_tenant_admin_reset_password() -> String {
        iam_core::crypto::random_password()
    }

    /// 管理端专用：在指定租户下修改或重置员工口令。`new_password` 为空则生成随机口令，并在返回值的 `(.., Some(明文))` 中给出一次性展示。
    pub async fn set_employee_password_for_tenant_admin(
        &self,
        employee_id: &str,
        tenant_id: &str,
        new_password: Option<&str>,
    ) -> Result<(EmployeeDto, Option<String>), IamCoreError> {
        let tid = TenantId::parse(tenant_id)?;
        let eid = employee_id.trim();
        if eid.is_empty() {
            return Err(IamCoreError::Validation("employee id required".into()));
        }
        self.repo
            .get_employee(eid, Some(tid.as_str()))
            .await?
            .ok_or_else(|| IamCoreError::Validation("employee not found".into()))?;

        let trimmed = new_password.map(str::trim).filter(|s| !s.is_empty());
        let (plain, hash) = match trimmed {
            Some(p) => (None, iam_core::hash_password(p)?),
            None => {
                let plain = Self::generate_tenant_admin_reset_password();
                (Some(plain.clone()), iam_core::hash_password(&plain)?)
            }
        };

        let emp = self
            .repo
            .update_employee(eid, None, Some(hash.as_str()), None, None, None, None, None)
            .await?
            .ok_or_else(|| IamCoreError::Validation("employee not found".into()))?;
        Ok((emp, plain))
    }

    pub async fn delete_employee_for_tenant_admin(
        &self,
        employee_id: &str,
        tenant_id: &str,
    ) -> Result<(), IamCoreError> {
        let tid = TenantId::parse(tenant_id)?;
        let eid = employee_id.trim();
        if eid.is_empty() {
            return Err(IamCoreError::Validation("employee id required".into()));
        }
        self.repo
            .get_employee(eid, Some(tid.as_str()))
            .await?
            .ok_or_else(|| IamCoreError::Validation("employee not found".into()))?;
        self.repo.delete_employee(eid, tid.as_str()).await
    }

    /// 解析租户 id：`tenant_code` 非空时按 `iam_tenants.code` 查找；**未传或空字符串时回退到 `code = 'default'` 的租户**（客户注册/登录等场景）。
    /// 员工密码登录未带 `tenant_code` 时**不要**依赖本函数，应使用 [`Self::find_employee_for_password_login`]（按 `iam_employees.tenant_id` 推断）。
    pub async fn resolve_login_tenant_id_for_employee(
        &self,
        tenant_code: Option<&str>,
    ) -> Result<String, IamCoreError> {
        self.repo
            .resolve_login_tenant_id_for_employee(tenant_code)
            .await
    }

    pub async fn find_employee_login_credential(
        &self,
        username: &str,
        tenant_id: Option<&str>,
        global_super_admin_only: bool,
    ) -> Result<Option<EmployeeLoginCredential>, IamCoreError> {
        self.repo
            .find_employee_login_credential(username, tenant_id, global_super_admin_only)
            .await
    }

    /// 员工密码登录：优先 `tenant_code` 解析租户再按 `(username, tenant)` 命中；未传编码则依赖 `iam_employees.tenant_id`（全库仅允许一行该用户名的租户账号，否则须传编码）。
    pub async fn find_employee_for_password_login(
        &self,
        username: &str,
        tenant_code: Option<&str>,
    ) -> Result<Option<EmployeeLoginCredential>, IamCoreError> {
        if let Some(code) = tenant_code.map(str::trim).filter(|s| !s.is_empty()) {
            let tid = self
                .repo
                .resolve_login_tenant_id_for_employee(Some(code))
                .await?;
            self.repo
                .find_employee_login_credential(username, Some(&tid), false)
                .await
        } else {
            self.repo
                .find_tenanted_employee_login_by_username(username)
                .await
        }
    }

    /// 校验员工账号密码；失败时一律 [`IamCoreError::Unauthorized`]。
    pub async fn authenticate_employee(
        &self,
        username: &str,
        password: &str,
        tenant_code: Option<&str>,
        global_super_admin_username: Option<&str>,
    ) -> Result<EmployeeDto, IamCoreError> {
        let is_global = global_super_admin_username
            .map(|u| username.trim().eq_ignore_ascii_case(u.trim()))
            .unwrap_or(false);
        let cred = if is_global {
            self.repo
                .find_employee_login_credential(username, None, true)
                .await?
        } else {
            self.find_employee_for_password_login(username, tenant_code)
                .await?
        }
        .ok_or(IamCoreError::Unauthorized)?;
        if !cred.is_active {
            return Err(IamCoreError::Unauthorized);
        }
        if !iam_core::verify_password(password.trim(), &cred.password_hash) {
            return Err(IamCoreError::Unauthorized);
        }
        self.repo
            .get_employee(&cred.id, None)
            .await?
            .ok_or(IamCoreError::Unauthorized)
    }
}
