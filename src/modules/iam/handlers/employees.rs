use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::{Extension, Json};
use flare_admin_iam::domain::dto::{EmployeeDto, RoleDto};
use flare_admin_iam::domain::repository::IamRepository;

use super::super::common::{
    current_caller, is_global_super_admin, is_reserved_global_super_admin_role_code, map_iam_error,
    resolve_managed_tenant,
};
use super::super::dto::{
    ApiResponse, RbacAssignEmployeeRoleBody, RbacCreateEmployeeBody, RbacEmployeeListQuery,
    RbacEmployeePasswordBody, RbacEmployeePasswordResponse, RbacUpdateEmployeeBody,
};
use super::super::options::RbacApiOptions;

pub async fn rbac_list_employees<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<RbacEmployeeListQuery>,
) -> Result<Json<ApiResponse<Vec<EmployeeDto>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let limit = q.limit.unwrap_or(100);
    let offset = q.offset.unwrap_or(0);
    let filter = flare_admin_iam::domain::dto::EmployeeListFilter {
        username: q.username,
        display_name: q.display_name,
        phone: q.phone,
        email: q.email,
    };
    let out = service
        .queries()
        .list_employees(limit, offset, &filter, Some(tenant_id.as_str()))
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_get_employee<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<super::roles::TenantScopeQuery>,
    Path(id): Path<String>,
) -> Result<Json<ApiResponse<EmployeeDto>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let u = service
        .queries()
        .get_employee(&id, Some(tenant_id.as_str()))
        .await
        .map_err(map_iam_error)?
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(ApiResponse::success(u)))
}

pub async fn rbac_create_employee<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<super::roles::TenantScopeQuery>,
    Json(body): Json<RbacCreateEmployeeBody>,
) -> Result<Json<ApiResponse<EmployeeDto>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let attrs = if body.attrs.is_null() {
        serde_json::json!({})
    } else {
        body.attrs
    };
    let out = service
        .commands()
        .create_employee(
            tenant_id.as_str(),
            &body.username,
            &body.password,
            body.display_name.as_deref(),
            body.avatar.as_deref(),
            body.phone.as_deref(),
            body.email.as_deref(),
            &attrs,
        )
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_update_employee<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    Path(id): Path<String>,
    Json(body): Json<RbacUpdateEmployeeBody>,
) -> Result<Json<ApiResponse<EmployeeDto>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let out = service
        .commands()
        .update_employee(
            &id,
            body.display_name.as_deref(),
            None,
            body.is_active,
            body.avatar.as_deref(),
            body.phone.as_deref(),
            body.email.as_deref(),
            body.attrs.as_ref(),
        )
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_set_employee_password<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<super::roles::TenantScopeQuery>,
    Path(id): Path<String>,
    Json(body): Json<RbacEmployeePasswordBody>,
) -> Result<Json<ApiResponse<RbacEmployeePasswordResponse>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let (employee, new_password) = service
        .commands()
        .set_employee_password_for_tenant_admin(&id, tenant_id.as_str(), body.password.as_deref())
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(RbacEmployeePasswordResponse {
        employee,
        new_password,
    })))
}

pub async fn rbac_delete_employee<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<super::roles::TenantScopeQuery>,
    Path(id): Path<String>,
) -> Result<Json<ApiResponse<&'static str>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    service
        .commands()
        .delete_employee_for_tenant_admin(&id, tenant_id.as_str())
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success("ok")))
}

pub async fn rbac_assign_employee_role<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<super::roles::TenantScopeQuery>,
    Path(employee_id): Path<String>,
    Json(body): Json<RbacAssignEmployeeRoleBody>,
) -> Result<Json<ApiResponse<&'static str>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;

    let role = service
        .queries()
        .get_role(&tenant_id, &body.role_id)
        .await
        .map_err(map_iam_error)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if is_reserved_global_super_admin_role_code(&role.code) && !is_global_super_admin(&caller) {
        return Err(StatusCode::FORBIDDEN);
    }

    service
        .commands()
        .assign_user_role(&tenant_id, &employee_id, &body.role_id)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success("ok")))
}

pub async fn rbac_remove_employee_role<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<super::roles::TenantScopeQuery>,
    Path(employee_id): Path<String>,
    Json(body): Json<RbacAssignEmployeeRoleBody>,
) -> Result<Json<ApiResponse<&'static str>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;

    let role = service
        .queries()
        .get_role(&tenant_id, &body.role_id)
        .await
        .map_err(map_iam_error)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if is_reserved_global_super_admin_role_code(&role.code) && !is_global_super_admin(&caller) {
        return Err(StatusCode::FORBIDDEN);
    }

    service
        .commands()
        .remove_user_role(&tenant_id, &employee_id, &body.role_id)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success("ok")))
}

pub async fn rbac_list_employee_roles<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<super::roles::TenantScopeQuery>,
    Path(employee_id): Path<String>,
) -> Result<Json<ApiResponse<Vec<RoleDto>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let mut out = service
        .queries()
        .list_user_roles(&tenant_id, &employee_id)
        .await
        .map_err(map_iam_error)?;
    if !is_global_super_admin(&caller) {
        out.retain(|r| !is_reserved_global_super_admin_role_code(&r.code));
    }
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_get_employee_permissions<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<super::roles::TenantScopeQuery>,
    Path(employee_id): Path<String>,
) -> Result<Json<ApiResponse<Vec<String>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let out = service
        .queries()
        .resolve_user_permissions(&tenant_id, &employee_id)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}
