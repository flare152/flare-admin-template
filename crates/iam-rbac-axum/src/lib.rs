//! IAM RBAC 与 Axum 的粘合层。
//!
//! ## 模块划分
//!
//! | 模块 | 职责 |
//! |------|------|
//! [`http`] | 管理端 RBAC JSON Handler、`RbacApiOptions`、路由注册 |
//! [`extract`] | Bearer Token、`CallerExtractor` / `TokenToCaller`（JWT 内 `tenant_id`） |
//! [`route_policy`] | 请求路径与内存策略表匹配 |

pub mod extract;
pub mod http;
pub mod route_policy;

pub use extract::{
    CallerExtractor, CallerFuture, RbacJwtCaller, TokenToCaller, TokenToCallerFuture,
    bearer_token_from_headers, caller_extractor_from_bearer, hs256_caller_extractor,
};
pub use http::{RbacApiOptions, register_rbac_routes};
pub use route_policy::{
    MatchedRoutePermission, http_route_path_matches, match_required_permission,
};

pub mod contract;
pub mod error;
