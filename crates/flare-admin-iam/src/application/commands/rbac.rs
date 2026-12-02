use crate::application::*;
pub struct CommandHandler<'a, R: IamRepository> {
    pub(in crate::application) repo: &'a R,
}
impl<R: IamRepository> CommandHandler<'_, R> {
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
        let password = a.password.as_str();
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
        let hash = flare_admin_kernel::hash_password(password)?;
        Ok(PreparedTenantInitialAdmin {
            id: flare_admin_kernel::global_next_id_string(),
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
        let hash = flare_admin_kernel::hash_password(password)?;
        let id = flare_admin_kernel::global_next_id_string();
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
            let t = p;
            if t.is_empty() {
                None
            } else {
                Some(flare_admin_kernel::hash_password(t)?)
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
        flare_admin_kernel::random_password()
    }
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

        let trimmed = new_password.filter(|s| !s.is_empty());
        let (plain, hash) = match trimmed {
            Some(p) => (None, flare_admin_kernel::hash_password(p)?),
            None => {
                let plain = Self::generate_tenant_admin_reset_password();
                (
                    Some(plain.clone()),
                    flare_admin_kernel::hash_password(&plain)?,
                )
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
}
