//! Platform kernel. The crate root keeps the transport- and persistence-independent shared
//! contracts (Error, Result, TenantId, paging, fault, localization); `persistence` maps SQLx
//! errors for infrastructure adapters only, `scheduler` is the job scheduler and `settings` the
//! typed settings context.
extern crate self as flare_admin_kernel;

use serde::Deserialize;
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Business(#[from] fault::Fault),
    #[error("error.auth.expired")]
    Unauthorized,
    #[error("error.auth.forbidden")]
    Forbidden,
    #[error("error.request.rate")]
    RateLimited,
    #[error("{0}")]
    Validation(String),
    #[error("error.record.missing")]
    NotFound,
    #[error("{0}")]
    Conflict(String),
    #[error("error.service.unavailable")]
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
        numeric(id, "租户 ID", "error.tenant.id").map(Self)
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
fn numeric(id: &str, name: &str, invalid: &str) -> Result<String> {
    required(id, name, 20)?;
    if !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::bad(invalid));
    }
    Ok(id.into())
}
/// One page of a list read: the rows and where they sit in the whole.
#[derive(Clone, Debug, PartialEq)]
pub struct Paged<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}
impl<T> Paged<T> {
    pub fn map<U>(self, f: impl FnMut(T) -> U) -> Paged<U> {
        Paged {
            items: self.items.into_iter().map(f).collect(),
            total: self.total,
            page: self.page,
            page_size: self.page_size,
        }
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

pub mod api;
pub mod crypto;
pub mod ids;
pub mod jobs;
pub mod jwt;
pub mod localization;

pub mod fault;

pub mod persistence;
pub mod resources;
/// The open unit of work as application ports receive it.
pub use persistence::unit_of_work::InTx;
pub mod scheduler;
pub mod snowflake;
pub mod stated_reason;
pub mod time_ms;
