use super::*;
use serde::Deserialize;
#[derive(Deserialize)]
pub struct Filter {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub keyword: Option<String>,
    pub status: Option<i32>,
}
pub struct QueryHandler<R>(pub R);
impl<R: AuditReadModel> QueryHandler<R> {
    pub async fn list(&self, tenant: Option<&str>, filter: Filter) -> Result<Value> {
        self.0.list(tenant, filter).await
    }
}
