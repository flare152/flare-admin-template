//! IAM 权限缓存的 **Redis** 实现。
//!
//! 可与应用其它 Redis 用法并存：专用于 `rbac:v1:tenant:…:user:…:perms` 等键。
//!
//! 员工账号（`flare_iam_employees`）使用同一 `user_sub` 维度的缓存键；`iam-rbac-sqlx` 在角色变更、
//! 目录用户改密/更新后会按租户调用 [`iam_rbac_core::PermissionCache::cache_del`] 失效对应条目。

pub mod cache;

pub use cache::RedisPermissionCache;
