//! RBAC 员工 JWT：`POST …/rbac/auth/login` 与 `POST …/rbac/auth/refresh`。
//! 登录主体只来自 `flare_iam_employees`，不耦合任何外部用户类型。

use std::sync::Arc;

use async_trait::async_trait;
use axum::Json;
use axum::extract::{Extension, State};
use axum::http::{HeaderMap, StatusCode};
use iam_core::Hs256AccessJwt;
use iam_rbac_core::domain::repository::IamRepository;

use super::dto::{ApiResponse, RbacEmployeeAuthToken, RbacEmployeeLoginBody};
use super::options::{RbacApiOptions, ServiceFactory};
use crate::extract::{RbacJwtCaller, bearer_token_from_headers, caller_extractor_from_bearer};

/// 将 `flare_iam_employees` 登录与 access 滑动续签接到 Axum RBAC 路由树。
#[async_trait]
pub trait EmployeeAuthBridge<S: Send + Sync>: Send + Sync {
    async fn employee_login(
        &self,
        state: &S,
        body: RbacEmployeeLoginBody,
    ) -> Result<Json<ApiResponse<RbacEmployeeAuthToken>>, StatusCode>;

    async fn employee_refresh(
        &self,
        state: &S,
        headers: &HeaderMap,
    ) -> Result<Json<ApiResponse<RbacEmployeeAuthToken>>, StatusCode>;
}

/// 通用员工 JWT 登录/续签桥：只依赖 [`IamService`](iam_rbac_core::application::IamService)
/// 与 HS256 JWT，不需要宿主为 RBAC 再写一套登录适配。
///
/// 规则：
/// - `global_super_admin_username` 登录后签发 `role=super_admin` 且不写 `tenant_id`；
/// - 其他员工必须且只能归属一个租户，JWT `tenant_id` 固化为该租户；
/// - 续签只延续原 claims，不接受请求头覆盖租户。
pub struct Hs256EmployeeAuthBridge<S, R: IamRepository> {
    service_factory: ServiceFactory<S, R>,
    jwt: Arc<Hs256AccessJwt>,
    refresh_grace_secs: i64,
    global_super_admin_username: Option<String>,
}

impl<S, R: IamRepository> Hs256EmployeeAuthBridge<S, R> {
    pub fn new(
        service_factory: ServiceFactory<S, R>,
        jwt: Arc<Hs256AccessJwt>,
        refresh_grace_secs: i64,
    ) -> Self {
        Self {
            service_factory,
            jwt,
            refresh_grace_secs,
            global_super_admin_username: None,
        }
    }

    pub fn with_global_super_admin_username(mut self, username: impl Into<String>) -> Self {
        let username = username.into().trim().to_string();
        self.global_super_admin_username = (!username.is_empty()).then_some(username);
        self
    }

    fn token_response(&self, token: String) -> Json<ApiResponse<RbacEmployeeAuthToken>> {
        Json(ApiResponse::success(RbacEmployeeAuthToken {
            access_token: token,
            token_type: "Bearer".to_string(),
            expires_in: self.jwt.ttl_secs(),
        }))
    }
}

#[async_trait]
impl<S, R> EmployeeAuthBridge<S> for Hs256EmployeeAuthBridge<S, R>
where
    S: Send + Sync,
    R: IamRepository + Send + Sync + 'static,
{
    async fn employee_login(
        &self,
        state: &S,
        body: RbacEmployeeLoginBody,
    ) -> Result<Json<ApiResponse<RbacEmployeeAuthToken>>, StatusCode> {
        let service = (self.service_factory)(state);
        let employee = service
            .queries()
            .authenticate_employee(
                &body.username,
                &body.password,
                body.tenant_code.as_deref(),
                self.global_super_admin_username.as_deref(),
            )
            .await
            .map_err(|e| crate::error::iam_status(&e))?;

        let is_global_super_admin = self
            .global_super_admin_username
            .as_deref()
            .map(|u| employee.username.trim().eq_ignore_ascii_case(u))
            .unwrap_or(false);
        let (role, tenant_id): (&str, Option<String>) = if is_global_super_admin {
            ("super_admin", None)
        } else {
            let tid = employee.tenant_id.clone().ok_or(StatusCode::FORBIDDEN)?;
            ("admin", Some(tid))
        };

        let token = self
            .jwt
            .issue(&employee.id, role, tenant_id.as_deref())
            .map_err(|e| match e {
                iam_core::JwtError::MissingTenantClaim => StatusCode::FORBIDDEN,
                iam_core::JwtError::Token(_) | iam_core::JwtError::RefreshDenied => {
                    StatusCode::INTERNAL_SERVER_ERROR
                }
            })?;
        Ok(self.token_response(token))
    }

    async fn employee_refresh(
        &self,
        _state: &S,
        headers: &HeaderMap,
    ) -> Result<Json<ApiResponse<RbacEmployeeAuthToken>>, StatusCode> {
        let token = bearer_token_from_headers(headers)?;
        let refreshed = self
            .jwt
            .refresh_within(&token, self.refresh_grace_secs)
            .map_err(|_| StatusCode::UNAUTHORIZED)?;
        Ok(self.token_response(refreshed))
    }
}

/// 构造 RBAC 默认 JWT caller extractor：仅从 Bearer JWT 解析 `sub/role/tenant_id`。
pub fn hs256_caller_extractor(jwt: Arc<Hs256AccessJwt>) -> crate::extract::CallerExtractor {
    caller_extractor_from_bearer(Arc::new(move |token: String| {
        let jwt = jwt.clone();
        Box::pin(async move {
            let claims = jwt.validate(&token).map_err(|_| StatusCode::UNAUTHORIZED)?;
            let tenant_id = claims.tenant_id_trimmed().map(str::to_string);
            Ok(RbacJwtCaller {
                user_sub: claims.sub,
                role: claims.role,
                tenant_id,
            })
        })
    }))
}

pub async fn rbac_employee_auth_login<S, R>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    Json(body): Json<RbacEmployeeLoginBody>,
) -> Result<Json<ApiResponse<RbacEmployeeAuthToken>>, StatusCode>
where
    S: Clone + Send + Sync + 'static,
    R: IamRepository + Send + Sync + 'static,
{
    let bridge = opts.employee_auth.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    bridge.employee_login(&s, body).await
}

pub async fn rbac_employee_auth_refresh<S, R>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<RbacEmployeeAuthToken>>, StatusCode>
where
    S: Clone + Send + Sync + 'static,
    R: IamRepository + Send + Sync + 'static,
{
    let bridge = opts.employee_auth.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    bridge.employee_refresh(&s, &headers).await
}
