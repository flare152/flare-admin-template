//! Shared contracts for flare admin contexts: errors, tenant/page types, IDs,
//! time, password hashing and access JWT. SQLx mapping lives behind the `sqlx` feature.
pub mod crypto;
pub mod fault;
pub mod ids;
#[cfg(feature = "sqlx")]
pub mod infrastructure;
pub mod jwt;
pub mod localization;
pub mod snowflake;
pub mod time;

pub use crypto::{PasswordError, hash_password, random_password, verify_password};
pub use ids::{
    SEED_EMPLOYEE_ADMIN_ID, SEED_EMPLOYEE_SUPER_ADMIN_ID, SEED_TENANT_DEFAULT_ID,
    is_decimal_id_string,
};
pub use jwt::{AccessTokenClaims, Hs256AccessJwt, JwtError};
use serde::Deserialize;
pub use snowflake::{
    DEFAULT_SNOWFLAKE_EPOCH_MS, SnowflakeError, SnowflakeGenerator, global_next_id_string,
};
pub use time::unix_millis_now;
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Business(#[from] fault::Fault),
    #[error("登录已失效，请重新登录")]
    Unauthorized,
    #[error("没有访问权限")]
    Forbidden,
    #[error("请求过于频繁，请稍后重试")]
    RateLimited,
    #[error("{0}")]
    Validation(String),
    #[error("记录不存在或不属于当前租户")]
    NotFound,
    #[error("{0}")]
    Conflict(String),
    #[error("服务暂不可用")]
    Unavailable,
}
pub type Result<T> = std::result::Result<T, Error>;
impl Error {
    pub fn bad(s: impl Into<String>) -> Self {
        Self::Validation(s.into())
    }
    pub fn missing() -> Self {
        Self::NotFound
    }
}
pub fn required(s: &str, name: &str, max: usize) -> Result<()> {
    if s.trim().is_empty() || s.chars().count() > max {
        return Err(Error::bad(format!("{name}不能为空且不能超过 {max} 个字符")));
    }
    Ok(())
}
/// Constructed from authenticated identity, never from a caller-supplied tenant header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TenantId(String);
impl TenantId {
    pub fn new(id: &str) -> Result<Self> {
        required(id, "租户 ID", 20)?;
        if !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::bad("租户 ID 无效"));
        }
        Ok(Self(id.into()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
#[derive(Deserialize, Default)]
pub struct Page {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub keyword: Option<String>,
}
impl Page {
    pub fn bounds(&self) -> (i64, i64) {
        (
            self.page.unwrap_or(1).clamp(1, 1_000_000),
            self.page_size.unwrap_or(20).clamp(1, 100),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_untrusted_tenant_identifiers() {
        for value in ["", "../1", "1 OR 1=1", "123456789012345678901"] {
            assert!(TenantId::new(value).is_err());
        }
        assert_eq!(TenantId::new("123").unwrap().as_str(), "123");
    }
    #[test]
    fn bounds_pagination() {
        assert_eq!(
            Page {
                page: Some(-1),
                page_size: Some(10000),
                keyword: None
            }
            .bounds(),
            (1, 100)
        );
    }
}
