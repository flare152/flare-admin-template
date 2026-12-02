use crate::application::service::filter_permissions_for_global_super_admin;
use crate::application::*;
pub struct QueryHandler<'a, R: IamReadRepository> {
    pub(in crate::application) repo: &'a R,
}
impl<R: IamReadRepository> QueryHandler<'_, R> {
    pub async fn count_tenants(&self) -> Result<i64, IamCoreError> {
        self.repo.count_tenants().await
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
    pub async fn list_tenant_permission_codes(
        &self,
        tenant_id: &str,
    ) -> Result<Vec<String>, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo
            .list_tenant_permission_codes(tenant.as_str())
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
    pub async fn list_roles(&self, tenant_id: &str) -> Result<Vec<RoleDto>, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo.list_roles(tenant.as_str()).await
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
    pub async fn list_tenant_pool_permissions(
        &self,
        tenant_id: &str,
    ) -> Result<Vec<PermissionDto>, IamCoreError> {
        let tenant = TenantId::parse(tenant_id)?;
        self.repo
            .list_tenant_pool_permissions(tenant.as_str())
            .await
    }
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
    pub async fn resolve_global_super_admin_navigation(
        &self,
    ) -> Result<AdminNavigationDto, IamCoreError> {
        let rows = self.list_permissions().await?;
        let resources = filter_permissions_for_global_super_admin(rows);
        Ok(assemblers::build_navigation(resources))
    }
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
    pub async fn list_employees(
        &self,
        limit: i64,
        offset: i64,
        filter: &crate::domain::dto::EmployeeListFilter,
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
        if !flare_admin_kernel::verify_password(password, &cred.password_hash) {
            return Err(IamCoreError::Unauthorized);
        }
        self.repo
            .get_employee(&cred.id, None)
            .await?
            .ok_or(IamCoreError::Unauthorized)
    }
}
