use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::{Extension, Json};
use iam_rbac_core::domain::repository::IamRepository;
use iam_rbac_core::dto::{TenantCreatePayload, TenantDto, TenantUpdatePayload};
use iam_rbac_core::{ACT_WRITE, OBJ_ADMIN_SETTINGS};

use super::super::common::{
    current_caller, effective_tenant_id, is_global_super_admin, map_iam_error,
};
use super::super::dto::{ApiResponse, RbacTenantPermsBody};
use super::super::options::RbacApiOptions;

fn ensure_tenant_scope(
    headers: &HeaderMap,
    caller: &crate::RbacJwtCaller,
    tenant_id: &str,
) -> Result<(), StatusCode> {
    if is_global_super_admin(caller) {
        return Ok(());
    }
    let jwt_tenant = effective_tenant_id(headers, caller).ok_or(StatusCode::FORBIDDEN)?;
    if jwt_tenant == tenant_id {
        Ok(())
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

pub async fn rbac_create_tenant<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Json(body): Json<TenantCreatePayload>,
) -> Result<Json<ApiResponse<TenantDto>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let sub = caller.user_sub.clone();
    if service
        .queries()
        .count_tenants()
        .await
        .map_err(map_iam_error)?
        > 0
        && !is_global_super_admin(&caller)
    {
        let tenant_id = effective_tenant_id(&headers, &caller).ok_or(StatusCode::FORBIDDEN)?;
        service
            .queries()
            .ensure_permission(&tenant_id, &sub, OBJ_ADMIN_SETTINGS, ACT_WRITE)
            .await
            .map_err(|_| StatusCode::FORBIDDEN)?;
    }
    let out = service
        .commands()
        .create_tenant(&sub, body)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_list_tenants<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<Vec<TenantDto>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let out = if is_global_super_admin(&caller) {
        service
            .queries()
            .list_all_tenants()
            .await
            .map_err(map_iam_error)?
    } else if let Some(tid) = effective_tenant_id(&headers, &caller) {
        service
            .queries()
            .get_tenant(&tid)
            .await
            .map_err(map_iam_error)?
            .into_iter()
            .collect()
    } else {
        return Err(StatusCode::FORBIDDEN);
    };
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_get_tenant<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<ApiResponse<TenantDto>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    ensure_tenant_scope(&headers, &caller, &id)?;
    let out = service
        .queries()
        .get_tenant(&id)
        .await
        .map_err(map_iam_error)?
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_update_tenant<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<TenantUpdatePayload>,
) -> Result<Json<ApiResponse<TenantDto>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    ensure_tenant_scope(&headers, &caller, &id)?;
    let out = service
        .commands()
        .update_tenant(&id, &body)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_delete_tenant<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<ApiResponse<&'static str>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    if !is_global_super_admin(&caller) {
        return Err(StatusCode::FORBIDDEN);
    }
    service
        .commands()
        .delete_tenant(&id)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success("ok")))
}

pub async fn rbac_grant_tenant_permissions<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<RbacTenantPermsBody>,
) -> Result<Json<ApiResponse<Vec<String>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    ensure_tenant_scope(&headers, &caller, &id)?;
    service
        .commands()
        .grant_tenant_permissions(&id, &body.permission_codes)
        .await
        .map_err(map_iam_error)?;
    let out = service
        .queries()
        .list_tenant_permission_codes(&id)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_get_tenant_permissions<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<ApiResponse<Vec<String>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    ensure_tenant_scope(&headers, &caller, &id)?;
    let out = service
        .queries()
        .list_tenant_permission_codes(&id)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}
