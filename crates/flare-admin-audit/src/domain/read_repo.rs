//! Read side of the audit context.
use async_trait::async_trait;
use flare_admin_kernel::Result;
use serde_json::Value;

/// What a listing asks for.
#[derive(Clone, Debug, Default)]
pub struct AuditFilter {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub keyword: Option<String>,
    pub status: Option<i32>,
    /// Platform accounts only: a tenant id, or `*` for every tenant; ignored for tenant accounts.
    pub tenant_id: Option<String>,
}
/// Which rows a listing may see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Rows recorded under this tenant (`None` = platform-level rows).
    Tenant(Option<String>),
    /// Every row; platform accounts asking for `*`.
    All,
}
impl Scope {
    /// Tenant accounts stay in their tenant; platform accounts choose via the filter.
    pub fn resolve(actor_tenant: Option<&str>, requested: Option<&str>) -> Scope {
        match (
            actor_tenant,
            requested.map(str::trim).filter(|r| !r.is_empty()),
        ) {
            (Some(t), _) => Scope::Tenant(Some(t.to_string())),
            (None, Some("*")) => Scope::All,
            (None, Some(t)) => Scope::Tenant(Some(t.to_string())),
            (None, None) => Scope::Tenant(None),
        }
    }
}
#[async_trait]
pub trait AuditReadModel: Send + Sync {
    async fn list(&self, scope: Scope, filter: AuditFilter) -> Result<Value>;
}
