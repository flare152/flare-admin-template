use super::*;
use serde::Serialize;
#[derive(Serialize)]
pub struct Record {
    pub id: String,
    pub code: String,
    pub name: String,
    pub location: String,
    pub custodian: String,
    pub description: String,
    pub quantity: i32,
    pub is_active: bool,
    pub revision: i64,
    pub created_at: i64,
    pub updated_at: i64,
}
#[derive(Serialize)]
pub struct RecordPage {
    pub items: Vec<Record>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}
pub struct QueryHandler<R>(pub R);
impl<R: AssetReadModel> QueryHandler<R> {
    pub async fn list(&self, tenant: &TenantId, page: Page) -> Result<RecordPage> {
        self.0.list(tenant, page).await
    }
    pub async fn detail(&self, tenant: &TenantId, id: &str) -> Result<Record> {
        self.0.detail(tenant, id).await
    }
}
