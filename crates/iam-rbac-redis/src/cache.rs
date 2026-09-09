//! 基于 Redis 的 [`iam_rbac_core::ports::PermissionCache`] 实现（GET / SETEX / DEL）。

use async_trait::async_trait;
use iam_core::IamCoreError;
use iam_rbac_core::PermissionCache;

#[derive(Clone)]
pub struct RedisPermissionCache {
    conn: redis::aio::ConnectionManager,
}

impl RedisPermissionCache {
    pub fn new(conn: redis::aio::ConnectionManager) -> Self {
        Self { conn }
    }
}

#[async_trait]
impl PermissionCache for RedisPermissionCache {
    async fn cache_get(&self, key: &str) -> Result<Option<String>, IamCoreError> {
        let mut conn = self.conn.clone();
        let v: Option<String> = redis::cmd("GET")
            .arg(key)
            .query_async(&mut conn)
            .await
            .map_err(|e| IamCoreError::ExternalService(format!("redis get failed: {e}")))?;
        Ok(v)
    }

    async fn cache_set_ex(
        &self,
        key: &str,
        value: &str,
        ttl_secs: usize,
    ) -> Result<(), IamCoreError> {
        let mut conn = self.conn.clone();
        let _: String = redis::cmd("SETEX")
            .arg(key)
            .arg(ttl_secs)
            .arg(value)
            .query_async(&mut conn)
            .await
            .map_err(|e| IamCoreError::ExternalService(format!("redis setex failed: {e}")))?;
        Ok(())
    }

    async fn cache_del(&self, key: &str) -> Result<(), IamCoreError> {
        let mut conn = self.conn.clone();
        let _: i64 = redis::cmd("DEL")
            .arg(key)
            .query_async(&mut conn)
            .await
            .map_err(|e| IamCoreError::ExternalService(format!("redis del failed: {e}")))?;
        Ok(())
    }
}
