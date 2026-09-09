#![allow(
    clippy::too_many_arguments,
    reason = "IAM adapter signatures retain explicit optional profile fields; new modules use input DTOs"
)]
//! IAM 数据访问：**PostgreSQL（SQLx）** 实现 [`iam_rbac_core::domain::repository::IamRepository`]。
//!
//! - [`pg`]：仓储实现、辅助函数、内置种子常量（含租户/角色/权限、**员工账号** `flare_iam_employees`、用户角色等）。
//! - [`load_http_route_policies`]：进程启动时加载路由策略快照（定义于 [`pg`]，crate 根再导出）。

pub mod pg;

pub use pg::{SqlxIamRepository, load_http_route_policies, user_perm_cache_key};
