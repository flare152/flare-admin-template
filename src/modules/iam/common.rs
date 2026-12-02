use axum::http::{HeaderMap, StatusCode};
use flare_admin_iam::IamCoreError;
use flare_admin_iam::domain::repository::IamRepository;

use flare_admin_http::extract::RbacJwtCaller;

use super::options::RbacApiOptions;

pub fn map_iam_error(err: IamCoreError) -> StatusCode {
    let e: IamCoreError = err;
    flare_admin_http::error::iam_status(&e)
}

pub async fn current_caller<S, R: IamRepository>(
    headers: &HeaderMap,
    opts: &RbacApiOptions<S, R>,
) -> Result<RbacJwtCaller, StatusCode> {
    (opts.caller_extractor)(headers).await
}

/// RBAC 管理面租户上下文只来自 JWT `tenant_id`，不接受 `X-Tenant-Id` 覆盖。
pub fn effective_tenant_id(_headers: &HeaderMap, caller: &RbacJwtCaller) -> Option<String> {
    caller
        .tenant_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// 全局超级管理：JWT role 为 `super_admin` 且无租户上下文。
pub fn is_global_super_admin(caller: &RbacJwtCaller) -> bool {
    caller.role == "super_admin"
        && caller
            .tenant_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_none()
}

/// 预置租户角色编码 `super_admin`：仅 [`is_global_super_admin`] 可见、可建、可改删；租户内其它主体不得在列表/分配中出现。
pub fn is_reserved_global_super_admin_role_code(code: &str) -> bool {
    code.trim().eq_ignore_ascii_case("super_admin")
}

/// RBAC 数据面接口：必须能从 JWT 解析出租户（[`effective_tenant_id`]）。
pub fn require_effective_tenant(
    headers: &HeaderMap,
    caller: &RbacJwtCaller,
) -> Result<String, StatusCode> {
    effective_tenant_id(headers, caller)
        .filter(|s| !s.is_empty())
        .ok_or(StatusCode::BAD_REQUEST)
}

/// 管理对象租户：普通账号只能使用 JWT 租户；全局 super_admin 必须显式选择一个目标租户。
pub fn resolve_managed_tenant(
    headers: &HeaderMap,
    caller: &RbacJwtCaller,
    requested_tenant_id: Option<&str>,
) -> Result<String, StatusCode> {
    if is_global_super_admin(caller) {
        return requested_tenant_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .ok_or(StatusCode::BAD_REQUEST);
    }
    let jwt_tenant = require_effective_tenant(headers, caller)?;
    if let Some(req) = requested_tenant_id.map(str::trim).filter(|s| !s.is_empty())
        && req != jwt_tenant
    {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(jwt_tenant)
}
