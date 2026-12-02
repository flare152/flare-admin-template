use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use flare_admin_iam::domain::dto::HttpRoutePolicy;
use flare_admin_iam::domain::repository::IamRepository;

use super::super::common::map_iam_error;
use super::super::dto::{ApiResponse, RbacRoutePolicyDeleteQuery, RbacRoutePolicyUpsertBody};
use super::super::options::RbacApiOptions;

pub async fn rbac_list_http_route_policies<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
) -> Result<Json<ApiResponse<Vec<HttpRoutePolicy>>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let out = service
        .queries()
        .list_http_route_policies()
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_upsert_http_route_policy<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    Json(body): Json<RbacRoutePolicyUpsertBody>,
) -> Result<Json<ApiResponse<HttpRoutePolicy>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    let out = service
        .commands()
        .upsert_http_route_policy(
            &body.method,
            &body.path_pattern,
            body.permission_id.as_deref(),
            body.obj.as_deref(),
            body.act.as_deref(),
            body.bypass,
            body.priority,
        )
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success(out)))
}

pub async fn rbac_delete_http_route_policy<S, R: IamRepository>(
    State(s): State<S>,
    Extension(opts): Extension<Arc<RbacApiOptions<S, R>>>,
    Query(q): Query<RbacRoutePolicyDeleteQuery>,
) -> Result<Json<ApiResponse<&'static str>>, StatusCode> {
    let service = (opts.service_factory)(&s);
    service
        .commands()
        .delete_http_route_policy(&q.method, &q.path_pattern)
        .await
        .map_err(map_iam_error)?;
    Ok(Json(ApiResponse::success("ok")))
}
