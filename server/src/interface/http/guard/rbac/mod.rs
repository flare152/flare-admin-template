//! IAM RBAC 与 Axum 的粘合层。
//!
//! ## 模块划分
//!
//! | 模块 | 职责 |
//! |------|------|
//! [`extract`] | Bearer Token、`CallerExtractor` / `TokenToCaller`（JWT 内 `tenant_id`） |
//! [`route_policy`] | 请求路径与内存策略表匹配 |
//!
//! 正常员工管理 HTTP 由 Platform 组合根拥有；不提供旧菜单/可写策略/虚拟管理员路由。

pub mod extract;

pub use extract::{
    CallerExtractor, CallerFuture, RbacJwtCaller, TokenToCaller, TokenToCallerFuture,
    bearer_token_from_headers, caller_extractor_from_bearer,
};

pub mod contract;
pub mod error;
