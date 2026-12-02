use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::{Extension, Json};
use flare_admin_iam::domain::dto::AdminNavigationDto;
use flare_admin_iam::domain::repository::IamRepository;

use super::super::common::{
    current_caller, effective_tenant_id, is_global_super_admin, map_iam_error,
    require_effective_tenant,
};
use super::super::dto::ApiResponse;
use super::super::options::RbacApiOptions;

pub async fn admin_me_permissions<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<Vec<String>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    if is_global_super_admin(&caller) {
        let out = service
            .queries()
            .resolve_global_super_admin_permission_codes()
            .await
            .map_err(map_iam_error)?;
        return Ok(Json(ApiResponse::success(out)));
    }
    let tenant_id = require_effective_tenant(&headers, &caller)?;
    let out = service
        .queries()
        .resolve_user_permissions(&tenant_id, &caller.user_sub)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn admin_me_navigation<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<AdminNavigationDto>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let caller = current_caller(&headers, &opts).await?;
    let nav = if is_global_super_admin(&caller) {
        service
            .queries()
            .resolve_global_super_admin_navigation()
            .await
            .map_err(map_iam_error)?
    } else {
        let tenant_id = effective_tenant_id(&headers, &caller);
        service
            .queries()
            .resolve_user_navigation(tenant_id.as_deref(), &caller.user_sub)
            .await
            .map_err(map_iam_error)?
    };
    Ok(Json(ApiResponse::success(nav)))
}
