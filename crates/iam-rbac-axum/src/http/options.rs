use std::sync::Arc;

use axum::Router;
use iam_core::Hs256AccessJwt;
use iam_rbac_core::application::IamService;
use iam_rbac_core::domain::repository::IamRepository;

use super::employee_auth::{EmployeeAuthBridge, Hs256EmployeeAuthBridge, hs256_caller_extractor};
use crate::extract::CallerExtractor;

pub type ServiceFactory<S, R> = Arc<dyn Fn(&S) -> IamService<R> + Send + Sync>;

#[derive(Clone)]
pub struct RbacApiOptions<S, R: IamRepository> {
    pub service_factory: ServiceFactory<S, R>,
    pub caller_extractor: CallerExtractor,
    /// 管理端 API 前缀，须与 `flare_iam_http_route_policies.path_pattern` 使用的前缀一致（默认 `/api/v1/admin`）。
    /// 路由注册为 `{admin_api_base}/rbac/...`、`{admin_api_base}/me/...`。
    /// 策略 `path_pattern` 可与 `iam_rbac_axum::http_route_path_matches` 对齐：尾 `*` 前缀匹配，或含 `/*/`
    /// 的单路径段占位（如 `{base}/rbac/tenants/*/permissions`）。
    pub admin_api_base: String,
    /// 若提供，则注册 `rbac/auth/login` 与 `rbac/auth/refresh`（员工 JWT）。
    pub employee_auth: Option<Arc<dyn EmployeeAuthBridge<S> + Send + Sync>>,
}

impl<S, R: IamRepository> RbacApiOptions<S, R> {
    pub fn new(service_factory: ServiceFactory<S, R>, caller_extractor: CallerExtractor) -> Self {
        Self {
            service_factory,
            caller_extractor,
            admin_api_base: "/api/v1/admin".to_string(),
            employee_auth: None,
        }
    }

    /// 注册 `POST …/rbac/auth/login` 与 `POST …/rbac/auth/refresh`。
    pub fn with_employee_auth(
        mut self,
        bridge: Arc<dyn EmployeeAuthBridge<S> + Send + Sync>,
    ) -> Self {
        self.employee_auth = Some(bridge);
        self
    }

    /// 使用 crate 内置 HS256 JWT 员工登录/续签与 caller extractor。
    ///
    /// 普通员工登录时必须只归属一个租户；`global_super_admin_username` 登录后签发无租户
    /// `super_admin` token，可跨租户管理。
    pub fn with_hs256_employee_auth(
        service_factory: ServiceFactory<S, R>,
        jwt: Arc<Hs256AccessJwt>,
        refresh_grace_secs: i64,
        global_super_admin_username: Option<String>,
    ) -> Self
    where
        S: Send + Sync + 'static,
        R: Send + Sync + 'static,
    {
        let mut bridge =
            Hs256EmployeeAuthBridge::new(service_factory.clone(), jwt.clone(), refresh_grace_secs);
        if let Some(username) = global_super_admin_username {
            bridge = bridge.with_global_super_admin_username(username);
        }
        Self {
            service_factory,
            caller_extractor: hs256_caller_extractor(jwt),
            admin_api_base: "/api/v1/admin".to_string(),
            employee_auth: Some(Arc::new(bridge)),
        }
    }

    /// 设置管理端前缀；空串回退默认。自动补 `/`、去尾部 `/`。
    pub fn with_admin_api_base(mut self, base: impl Into<String>) -> Self {
        let mut b = base.into().trim().to_string();
        if b.is_empty() {
            b = "/api/v1/admin".to_string();
        }
        if !b.starts_with('/') {
            b.insert(0, '/');
        }
        while b.len() > 1 && b.ends_with('/') {
            b.pop();
        }
        self.admin_api_base = b;
        self
    }
}

pub fn register_rbac_routes<S, R>(router: Router<S>, options: RbacApiOptions<S, R>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    R: IamRepository + Send + Sync + 'static,
{
    use axum::Extension;
    use axum::routing::{delete, get, post};

    use super::employee_auth;
    use super::handlers;

    let register_employee_auth = options.employee_auth.is_some();
    let base = options.admin_api_base.clone();
    let p = move |rel: &str| {
        let base = base.trim_end_matches('/');
        let rel = rel.trim_start_matches('/');
        format!("{base}/{rel}")
    };

    let mut r = router;

    // --- 认证（JWT）：须置于最前，便于阅读与策略维护 ---
    if register_employee_auth {
        r = r
            .route(
                &p("rbac/auth/login"),
                post(employee_auth::rbac_employee_auth_login::<S, R>),
            )
            .route(
                &p("rbac/auth/refresh"),
                post(employee_auth::rbac_employee_auth_refresh::<S, R>),
            );
    }

    // --- employees（含租户内角色与权限解析）---
    r = r
        .route(
            &p("rbac/employees"),
            get(handlers::employees::rbac_list_employees::<S, R>)
                .post(handlers::employees::rbac_create_employee::<S, R>),
        )
        .route(
            &p("rbac/employees/{id}/password"),
            post(handlers::employees::rbac_set_employee_password::<S, R>),
        )
        .route(
            &p("rbac/employees/{id}"),
            get(handlers::employees::rbac_get_employee::<S, R>)
                .put(handlers::employees::rbac_update_employee::<S, R>)
                .delete(handlers::employees::rbac_delete_employee::<S, R>),
        )
        .route(
            &p("rbac/employees/{id}/roles"),
            get(handlers::employees::rbac_list_employee_roles::<S, R>)
                .post(handlers::employees::rbac_assign_employee_role::<S, R>)
                .delete(handlers::employees::rbac_remove_employee_role::<S, R>),
        )
        .route(
            &p("rbac/employees/{id}/permissions"),
            get(handlers::employees::rbac_get_employee_permissions::<S, R>),
        );

    // --- me ---
    r = r
        .route(
            &p("me/navigation"),
            get(handlers::me::admin_me_navigation::<S, R>),
        )
        .route(
            &p("me/permissions"),
            get(handlers::me::admin_me_permissions::<S, R>),
        );

    // --- http-route-policies ---
    r = r.route(
        &p("rbac/http-route-policies"),
        get(handlers::policies::rbac_list_http_route_policies::<S, R>)
            .put(handlers::policies::rbac_upsert_http_route_policy::<S, R>)
            .delete(handlers::policies::rbac_delete_http_route_policy::<S, R>),
    );

    // --- permissions ---
    r = r
        .route(
            &p("rbac/permissions"),
            get(handlers::permissions::rbac_list_permissions::<S, R>)
                .post(handlers::permissions::rbac_upsert_permission::<S, R>),
        )
        .route(
            &p("rbac/permissions/page"),
            get(handlers::permissions::rbac_list_permissions_paged::<S, R>),
        )
        .route(
            &p("rbac/permissions/tenant-pool"),
            get(handlers::permissions::rbac_list_tenant_pool_permissions::<S, R>),
        )
        .route(
            &p("rbac/permissions/parent-select-tree"),
            get(handlers::permissions::rbac_list_permissions_parent_select_tree::<S, R>),
        )
        .route(
            &p("rbac/permissions/{code}"),
            delete(handlers::permissions::rbac_delete_permission::<S, R>),
        );

    // --- roles ---
    r = r
        .route(
            &p("rbac/roles"),
            get(handlers::roles::rbac_list_roles::<S, R>)
                .post(handlers::roles::rbac_create_role::<S, R>),
        )
        .route(
            &p("rbac/roles/{id}"),
            get(handlers::roles::rbac_get_role::<S, R>)
                .put(handlers::roles::rbac_update_role::<S, R>)
                .delete(handlers::roles::rbac_delete_role::<S, R>),
        )
        .route(
            &p("rbac/roles/{id}/permissions"),
            get(handlers::roles::rbac_get_role_permissions::<S, R>)
                .put(handlers::roles::rbac_grant_role_permissions::<S, R>),
        );

    // --- tenants ---
    r = r
        .route(
            &p("rbac/tenants"),
            get(handlers::tenants::rbac_list_tenants::<S, R>)
                .post(handlers::tenants::rbac_create_tenant::<S, R>),
        )
        .route(
            &p("rbac/tenants/{id}"),
            get(handlers::tenants::rbac_get_tenant::<S, R>)
                .put(handlers::tenants::rbac_update_tenant::<S, R>)
                .delete(handlers::tenants::rbac_delete_tenant::<S, R>),
        )
        .route(
            &p("rbac/tenants/{id}/permissions"),
            get(handlers::tenants::rbac_get_tenant_permissions::<S, R>)
                .put(handlers::tenants::rbac_grant_tenant_permissions::<S, R>),
        );

    r.layer(Extension(Arc::new(options)))
}
