use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::{Extension, Json};
use flare_admin_iam::domain::dto::{
    PermissionDto, PermissionPageDto, PermissionParentSelectNodeDto, PermissionUpsertDto,
};
use flare_admin_iam::domain::repository::IamRepository;

use super::super::common::{current_caller, map_iam_error, resolve_managed_tenant};
use super::super::dto::{
    ApiResponse, RbacPermissionParentTreeQuery, RbacPermissionUpsertBody, RbacPermissionsPageQuery,
};
use super::super::options::RbacApiOptions;

pub async fn rbac_list_permissions<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
) -> Result<Json<ApiResponse<Vec<PermissionDto>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let out = service
        .queries()
        .list_permissions()
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

/// 当前 JWT / 头上下文的租户权限池（用于角色授权等）。
pub async fn rbac_list_tenant_pool_permissions<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Query(q): Query<super::roles::TenantScopeQuery>,
) -> Result<Json<ApiResponse<Vec<PermissionDto>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let tenant_id = resolve_managed_tenant(&headers, &caller, q.tenant_id.as_deref())?;
    let out = service
        .queries()
        .list_tenant_pool_permissions(&tenant_id)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_list_permissions_paged<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    Query(q): Query<RbacPermissionsPageQuery>,
) -> Result<Json<ApiResponse<PermissionPageDto>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let out = service
        .queries()
        .list_permissions_page_tree(
            q.page.unwrap_or(1),
            q.page_size.unwrap_or(10),
            q.name.as_deref(),
            q.code.as_deref(),
            q.resource_type.as_deref(),
        )
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_list_permissions_parent_select_tree<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    Query(q): Query<RbacPermissionParentTreeQuery>,
) -> Result<Json<ApiResponse<Vec<PermissionParentSelectNodeDto>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let out = service
        .queries()
        .list_permissions_parent_select_tree(q.exclude.as_deref())
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_upsert_permission<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    Json(body): Json<RbacPermissionUpsertBody>,
) -> Result<Json<ApiResponse<PermissionDto>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let out = service
        .commands()
        .upsert_permission(PermissionUpsertDto {
            code: body.code,
            name: body.name,
            description: body.description,
            resource_type: body.resource_type,
            parent_code: body.parent_code,
            route_name: body.route_name,
            route_path: body.route_path,
            component_path: body.component_path,
            icon: body.icon,
            sort_order: body.sort_order,
            visible: body.visible,
            api_method: body.api_method,
            api_path: body.api_path,
            api_resources: body.api_resources,
        })
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_delete_permission<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    Path(code): Path<String>,
) -> Result<Json<ApiResponse<&'static str>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    service
        .commands()
        .delete_permission(&code)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success("ok")))
}
