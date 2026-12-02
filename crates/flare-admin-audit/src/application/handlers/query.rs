use crate::domain::read_repo::{AuditFilter, AuditReadModel, Scope};
use flare_admin_kernel::Result;
use serde_json::Value;
pub struct QueryHandler<R>(pub R);
impl<R: AuditReadModel> QueryHandler<R> {
    pub async fn list(&self, actor_tenant: Option<&str>, filter: AuditFilter) -> Result<Value> {
        let scope = Scope::resolve(actor_tenant, filter.tenant_id.as_deref());
        self.0.list(scope, filter).await
    }
}
