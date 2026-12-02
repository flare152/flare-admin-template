use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::{Extension, Json};
use flare_admin_iam::domain::dto::RoleDto;
use flare_admin_iam::domain::repository::IamRepository;

use flare_admin_http::extract::RbacJwtCaller;

use super::super::common::{
    current_caller, is_global_super_admin, is_reserved_global_super_admin_role_code, map_iam_error,
    resolve_managed_tenant,
};
use super::super::dto::{ApiResponse, RbacCreateRoleBody, RbacRolePermsBody, RbacUpdateRoleBody};
use super::super::options::RbacApiOptions;

#[derive(Debug, serde::Deserialize)]
pub struct TenantScopeQuery {
    pub tenant_id: Option<String>,
}

/// 非全局 JWT 时，`super_admin` 角色视为不存在（404），避免管理员探测或误操作预置角色。
async fn mask_reserved_role<R: IamRepository>(
    service: &flare_admin_iam::application::IamService<R>,
    tenant_id: &str,
    role_id: &str,
    caller: &RbacJwtCaller,
) -> Result<RoleDto, StatusCode> {
    let out = service
        .queries()
        .get_role(tenant_id, role_id)
        .await
        .map_err(map_iam_error)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if is_reserved_global_super_admin_role_code(&out.code) && !is_global_super_admin(caller) {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(out)
}

pub async fn rbac_create_role<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<TenantScopeQuery>,
    Json(body): Json<RbacCreateRoleBody>,
) -> Result<Json<ApiResponse<RoleDto>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    if is_reserved_global_super_admin_role_code(&body.code) && !is_global_super_admin(&caller) {
        return Err(StatusCode::FORBIDDEN);
    }
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let out = service
        .commands()
        .create_role(
            &tenant_id,
            &body.code,
            &body.name,
            body.description.as_deref(),
        )
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_list_roles<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<TenantScopeQuery>,
) -> Result<Json<ApiResponse<Vec<RoleDto>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let mut out = service
        .queries()
        .list_roles(&tenant_id)
        .await
        .map_err(map_iam_error)?;
    if !is_global_super_admin(&caller) {
        out.retain(|r| !is_reserved_global_super_admin_role_code(&r.code));
    }
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_get_role<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<TenantScopeQuery>,
    Path(id): Path<String>,
) -> Result<Json<ApiResponse<RoleDto>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let out = mask_reserved_role(&service, &tenant_id, &id, &caller).await?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_update_role<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<TenantScopeQuery>,
    Path(id): Path<String>,
    Json(body): Json<RbacUpdateRoleBody>,
) -> Result<Json<ApiResponse<RoleDto>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let _ = mask_reserved_role(&service, &tenant_id, &id, &caller).await?;
    if is_reserved_global_super_admin_role_code(&body.code) && !is_global_super_admin(&caller) {
        return Err(StatusCode::FORBIDDEN);
    }
    let out = service
        .commands()
        .update_role(
            &tenant_id,
            &id,
            &body.code,
            &body.name,
            body.description.as_deref(),
        )
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_delete_role<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<TenantScopeQuery>,
    Path(id): Path<String>,
) -> Result<Json<ApiResponse<&'static str>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let _ = mask_reserved_role(&service, &tenant_id, &id, &caller).await?;
    service
        .commands()
        .delete_role(&tenant_id, &id)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success("ok")))
}

pub async fn rbac_grant_role_permissions<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<TenantScopeQuery>,
    Path(id): Path<String>,
    Json(body): Json<RbacRolePermsBody>,
) -> Result<Json<ApiResponse<Vec<String>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let _ = mask_reserved_role(&service, &tenant_id, &id, &caller).await?;
    service
        .commands()
        .grant_role_permissions(&tenant_id, &id, &body.permission_codes)
        .await
        .map_err(map_iam_error)?;
    let out = service
        .queries()
        .list_role_permission_codes(&tenant_id, &id)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_get_role_permissions<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<TenantScopeQuery>,
    Path(id): Path<String>,
) -> Result<Json<ApiResponse<Vec<String>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let _ = mask_reserved_role(&service, &tenant_id, &id, &caller).await?;
    let out = service
        .queries()
        .list_role_permission_codes(&tenant_id, &id)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}
