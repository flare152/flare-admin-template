pub mod commands;
pub mod queries;
use crate::domain::{Completion, Operation};
use async_trait::async_trait;
use flare_admin_kernel::Result;
use serde_json::Value;
#[async_trait]
pub trait AuditRepository: Send + Sync {
    async fn reserve(&self, event: Operation) -> Result<()>;
    async fn complete(&self, result: Completion) -> Result<()>;
}
#[async_trait]
pub trait AuditReadModel: Send + Sync {
    async fn list(&self, tenant: Option<&str>, filter: queries::Filter) -> Result<Value>;
}
