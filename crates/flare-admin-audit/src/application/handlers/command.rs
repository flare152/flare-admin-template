use crate::domain::write_repo::AuditRepository;
use crate::domain::{Completion, Operation};
use flare_admin_kernel::Result;
pub struct CommandHandler<R>(pub R);
impl<R: AuditRepository> CommandHandler<R> {
    pub async fn reserve(&self, e: Operation) -> Result<()> {
        e.validate()?;
        self.0.reserve(e).await
    }
    pub async fn complete(&self, r: Completion) -> Result<()> {
        r.validate()?;
        self.0.complete(r).await
    }
}
