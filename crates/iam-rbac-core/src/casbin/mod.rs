//! 遗留 Casbin 内存 RBAC（subject / obj / act）。
//!
//! 生产管理端权限以 `IamService` + DB `iam_*` 为准；本模块可与消息网关等非 HTTP 场景共存。

pub mod constants;
mod engine;

pub use constants::{
    ACT_READ, ACT_WRITE, OBJ_ADMIN_ME, OBJ_ADMIN_SETTINGS, OBJ_RBAC_ASSIGNMENTS,
    OBJ_RBAC_PERMISSIONS, OBJ_RBAC_ROLES, OBJ_RBAC_TENANTS, SUB_ADMIN, SUB_MANAGER, SUB_MEMBER,
};
pub use engine::{Permission, RbacEngine};
