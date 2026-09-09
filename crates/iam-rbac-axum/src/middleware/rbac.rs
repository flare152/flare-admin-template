use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::Response;
use iam_rbac_core::application::{
    IamService, global_super_admin_effective_permission_code_allowed,
};
use iam_rbac_core::domain::PermissionCode;
use iam_rbac_core::domain::repository::IamRepository;
use iam_rbac_core::dto::HttpRoutePolicy;
use iam_rbac_core::guards as iam_guards;

use crate::extract::CallerExtractor;
use crate::http::common::{effective_tenant_id, is_global_super_admin};
use crate::route_policy::{MatchedRoutePermission, match_required_permission};

/// 挂载在 `register_rbac_routes` 上的 [`axum::middleware::from_fn_with_state`] 状态。
///
/// - `service`：当前进程的 IAM 应用服务（通常内含 Sqlx + Redis 缓存）。
/// - `policies`：启动时从 DB 加载的快照，热路径只读。
/// - `caller_extractor`：由接入层注入，把 Bearer 换成 [`crate::extract::RbacJwtCaller`]（含 JWT 内租户）。
pub struct RbacMiddlewareState<R: IamRepository> {
    pub service: Arc<IamService<R>>,
    pub policies: Arc<Vec<HttpRoutePolicy>>,
    pub caller_extractor: CallerExtractor,
}

impl<R: IamRepository> Clone for RbacMiddlewareState<R> {
    fn clone(&self) -> Self {
        Self {
            service: self.service.clone(),
            policies: self.policies.clone(),
            caller_extractor: self.caller_extractor.clone(),
        }
    }
}

/// 是否在任一可用租户上下文中具备 IAM **`super_admin`**（`flare_iam_roles.code = super_admin`）。
///
/// 若 `tenant_hint` 有值（JWT 内 `tenant_id`）则只查该租户；
/// - 否则在 [`IamService::list_tenants_by_user_sub`] 结果上逐项探测（任一为 super_admin 即放行中间件层校验）。
async fn resolve_super_admin_bypass<R: IamRepository>(
    service: &IamService<R>,
    tenant_hint: Option<&str>,
    user_sub: &str,
) -> Result<bool, StatusCode> {
    if let Some(tid) = tenant_hint.filter(|s| !s.is_empty()) {
        return service
            .queries()
            .user_is_super_admin(tid, user_sub)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
    }
    let tenants = service
        .queries()
        .list_tenants_by_user_sub(user_sub)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    for t in &tenants {
        if service
            .queries()
            .user_is_super_admin(&t.id, user_sub)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// 路由级 RBAC：命中策略且非 bypass → 解析调用方 →（**全局** `super_admin` 仅允许租户/权限管理相关码）→ 否则租户内校验。
pub async fn rbac_middleware<R: IamRepository + Send + Sync + 'static>(
    State(state): State<RbacMiddlewareState<R>>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let (parts, body) = request.into_parts();
    let method = parts.method.clone();
    let path = parts.uri.path().to_string();
    let headers = parts.headers.clone();
    let request = Request::from_parts(parts, body);

    let Some(req_perm) = match_required_permission(&method, &path, &state.policies) else {
        return Ok(next.run(request).await);
    };
    let need = req_perm.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let caller = (state.caller_extractor)(&headers).await?;
    let user_sub = caller.user_sub.clone();
    if is_global_super_admin(&caller) {
        match &need {
            MatchedRoutePermission::PermissionCode(code) => {
                if !global_super_admin_effective_permission_code_allowed(code) {
                    return Err(StatusCode::FORBIDDEN);
                }
            }
            MatchedRoutePermission::ObjAct(obj, act) => {
                let Ok(pc) = PermissionCode::from_obj_act(obj, act) else {
                    return Err(StatusCode::FORBIDDEN);
                };
                if !global_super_admin_effective_permission_code_allowed(pc.as_str()) {
                    return Err(StatusCode::FORBIDDEN);
                }
            }
        }
        return Ok(next.run(request).await);
    }
    let effective_tenant = effective_tenant_id(&headers, &caller);

    if resolve_super_admin_bypass(
        state.service.as_ref(),
        effective_tenant.as_deref(),
        &user_sub,
    )
    .await?
    {
        return Ok(next.run(request).await);
    }

    let tenant_id = effective_tenant.as_deref().ok_or(StatusCode::FORBIDDEN)?;
    match need {
        MatchedRoutePermission::PermissionCode(code) => {
            iam_guards::ensure_permission_by_code(
                state.service.as_ref(),
                tenant_id,
                &user_sub,
                &code,
            )
            .await
            .map_err(|_| StatusCode::FORBIDDEN)?;
        }
        MatchedRoutePermission::ObjAct(obj, act) => {
            iam_guards::ensure_permission(state.service.as_ref(), tenant_id, &user_sub, &obj, &act)
                .await
                .map_err(|_| StatusCode::FORBIDDEN)?;
        }
    }

    Ok(next.run(request).await)
}
