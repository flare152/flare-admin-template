//! Write side of the audit context.
use super::{Completion, Operation};
use async_trait::async_trait;
use flare_admin_kernel::Result;

#[async_trait]
pub trait AuditRepository: Send + Sync {
    async fn reserve(&self, event: Operation) -> Result<()>;
    async fn complete(&self, result: Completion) -> Result<()>;
}
