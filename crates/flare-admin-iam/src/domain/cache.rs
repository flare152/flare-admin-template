//! 权限解析结果缓存端口；由 `infrastructure::rbac` 命中，默认 [`NoOpPermissionCache`]，可按需自定义实现。

use async_trait::async_trait;

use crate::IamCoreError;

#[async_trait]
pub trait PermissionCache: Send + Sync {
    async fn cache_get(&self, key: &str) -> Result<Option<String>, IamCoreError>;
    async fn cache_set_ex(
        &self,
        key: &str,
        value: &str,
        ttl_secs: usize,
    ) -> Result<(), IamCoreError>;
    async fn cache_del(&self, key: &str) -> Result<(), IamCoreError>;
}

/// 无 Redis 等缓存时的空实现（权限解析不落缓存，仍正确）。
#[derive(Clone, Copy, Debug, Default)]
pub struct NoOpPermissionCache;

#[async_trait]
impl PermissionCache for NoOpPermissionCache {
    async fn cache_get(&self, _key: &str) -> Result<Option<String>, IamCoreError> {
        Ok(None)
    }

    async fn cache_set_ex(
        &self,
        _key: &str,
        _value: &str,
        _ttl_secs: usize,
    ) -> Result<(), IamCoreError> {
        Ok(())
    }

    async fn cache_del(&self, _key: &str) -> Result<(), IamCoreError> {
        Ok(())
    }
}
