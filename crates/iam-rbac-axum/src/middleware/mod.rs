//! Axum `route_layer` 用的 RBAC 门禁：按内存策略表匹配路径 → 解析 subject → 租户上下文 → IAM 校验。
//!
//! 与 [`crate::route_policy`]、`iam_rbac_core::guards` 配合；**不做** Casbin 内存 enforce。

mod rbac;

pub use rbac::{RbacMiddlewareState, rbac_middleware};
