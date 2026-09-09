//! 出站端口（六边形架构）：缓存、外部系统等 trait。

pub mod cache;

pub use cache::{NoOpPermissionCache, PermissionCache};
