//! IAM RBAC 与 Axum 的粘合层。
//!
//! ## 模块划分
//!
//! | 模块 | 职责 |
//! |------|------|
//! [`http`] | 管理端 RBAC JSON Handler、`RbacApiOptions`、路由注册 |
//! [`extract`] | Bearer Token、`CallerExtractor` / `TokenToCaller`（JWT 内 `tenant_id`） |
//! [`headers`] | 辅助函数；读取原始 `X-Tenant-Id` 见 [`crate::header_utils::tenant_id_from_headers`]（**不得用于替代 JWT 租户做鉴权**） |
//! [`middleware`] | `route_layer` RBAC（策略匹配 + super_admin 短路 + IAM） |
//! [`route_policy`] | 请求路径与内存策略表匹配 |
//! [`register`] | [`register_rbac`]（[`http::register_rbac_routes`] + [`middleware::rbac_middleware`]） |
//!
//! [`register_rbac`] 在 [`register`] 模块实现，crate 根再导出以保持原有导入路径。

pub mod extract;
pub mod headers;
pub mod http;
pub mod middleware;
pub mod register;
pub mod route_policy;

pub use extract::{
    CallerExtractor, CallerFuture, RbacJwtCaller, TokenToCaller, TokenToCallerFuture,
    bearer_token_from_headers, caller_extractor_from_bearer,
};
pub use headers::{ensure_permission_from_headers, tenant_id_from_headers};
pub use http::{
    EmployeeAuthBridge, Hs256EmployeeAuthBridge, RbacApiOptions, hs256_caller_extractor,
    register_rbac_routes,
};
pub use middleware::{RbacMiddlewareState, rbac_middleware};
pub use route_policy::{
    MatchedRoutePermission, http_route_path_matches, match_required_permission,
};

pub use register::register_rbac;

pub mod contract;
pub mod error;
pub mod header_utils;
