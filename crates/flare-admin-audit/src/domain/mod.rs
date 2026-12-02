pub mod events;
pub mod read_repo;
pub mod write_repo;
use flare_admin_kernel::{Result, required};

/// The Audit context keeps historical operation evidence after a tenant is removed.
/// This is a policy decision, not an observed row count or successful deletion receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TenantPurgeDisposition {
    PreserveHistory,
}

/// Append before executing a mutation. Credentials and request payloads are intentionally absent.
pub struct Operation {
    pub request_id: String,
    pub tenant_id: Option<String>,
    pub actor_id: Option<String>,
    pub actor_name: String,
    pub method: String,
    pub path: String,
    pub ip: String,
}
impl Operation {
    pub fn validate(&self) -> Result<()> {
        required(&self.request_id, "请求 ID", 128)?;
        required(&self.method, "方法", 16)?;
        required(&self.path, "路径", 4096)
    }
}
pub struct Completion {
    pub request_id: String,
    pub status: i32,
    pub duration_ms: i64,
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    pub tenant_id: Option<String>,
}
impl Completion {
    pub fn validate(&self) -> Result<()> {
        if !(100..=599).contains(&self.status) || self.duration_ms < 0 {
            return Err(flare_admin_kernel::Error::bad("error.audit.result"));
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completion_requires_http_status() {
        assert!(
            Completion {
                request_id: "r".into(),
                status: 0,
                duration_ms: 0,
                actor_id: None,
                actor_name: None,
                tenant_id: None
            }
            .validate()
            .is_err()
        );
    }
}
