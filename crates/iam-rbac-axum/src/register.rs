//! 将 RBAC JSON 路由与 [`crate::middleware::rbac_middleware`] 一次性挂到同一 `Router` 上。

use std::sync::Arc;

use axum::Router;
use axum::middleware as axum_middleware;
use iam_rbac_core::domain::repository::IamRepository;
use iam_rbac_core::dto::HttpRoutePolicy;

use crate::http::{RbacApiOptions, register_rbac_routes};
use crate::middleware::{RbacMiddlewareState, rbac_middleware};

/// 注册 RBAC JSON API，并在相同路由树上挂载 [`crate::middleware::rbac_middleware`]。
pub fn register_rbac<S, R>(
    router: Router<S>,
    api_options: RbacApiOptions<S, R>,
    app_state: &S,
    policies: Arc<Vec<HttpRoutePolicy>>,
) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    R: IamRepository + Send + Sync + 'static,
{
    let middleware_state = RbacMiddlewareState {
        service: Arc::new((api_options.service_factory)(app_state)),
        policies,
        caller_extractor: api_options.caller_extractor.clone(),
    };

    register_rbac_routes(router, api_options).route_layer(axum_middleware::from_fn_with_state(
        middleware_state,
        rbac_middleware::<R>,
    ))
}
