#![allow(
    clippy::too_many_arguments,
    reason = "IAM adapter signatures retain explicit optional profile fields; new modules use input DTOs"
)]
//! **IAM RBAC 核心**：领域 ID、仓储契约、`IamService` 编排、DTO、Casbin 可选引擎、权限缓存端口。
//!
//! ## 目录约定
//!
//! | 路径 | 职责 |
//! |------|------|
//! [`dto`] | JSON / API 传输结构 |
//! [`domain`] | `TenantId` / `UserSub` / `PermissionCode` 与 [`domain::repository::IamRepository`] |
//! [`application`] | [`application::IamService`] 与组装器 |
//! [`ports`] | [`ports::PermissionCache`]、[`ports::NoOpPermissionCache`] |
//! [`guards`] | 对 [`IamService`] 的薄包装（供 Axum 等调用） |
//! [`casbin`] | 内存 Casbin（与 DB IAM 并行，勿与 JWT `role` 混淆） |
//! 错误类型直接使用 [`iam_core::IamCoreError`]（见 `iam-core` 的 `error` 模块）。 |
//!
//! 密码哈希与校验见 [`iam_core::hash_password`] / [`iam_core::verify_password`]。
//!
//! DTO 一律通过 [`dto`] 路径引用（例如 `iam_rbac_core::dto::TenantDto`），避免 crate 根命名污染。

pub mod application;
pub mod casbin;
pub mod domain;
pub mod dto;
pub mod guards;
pub mod ports;
pub mod tenant_pool_policy;

pub use iam_core::{IamCoreError, hash_password, verify_password};
pub use ports::{NoOpPermissionCache, PermissionCache};
pub use tenant_pool_policy::tenant_permission_pool_forbidden_code;

pub use casbin::{
    ACT_READ, ACT_WRITE, OBJ_ADMIN_ME, OBJ_ADMIN_SETTINGS, OBJ_RBAC_ASSIGNMENTS,
    OBJ_RBAC_PERMISSIONS, OBJ_RBAC_ROLES, OBJ_RBAC_TENANTS, Permission, RbacEngine, SUB_ADMIN,
    SUB_MANAGER, SUB_MEMBER,
};
