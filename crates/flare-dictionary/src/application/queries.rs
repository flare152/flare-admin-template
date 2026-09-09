use super::*;
pub struct QueryHandler<R>(pub R);
impl<R: DictionaryReadModel> QueryHandler<R> {
    pub async fn list(&self, t: &TenantId, p: Page) -> Result<Value> {
        self.0.list(t, p).await
    }
    pub async fn detail(&self, t: &TenantId, id: &str, by_code: bool) -> Result<Value> {
        self.0.detail(t, id, by_code).await
    }
    pub async fn count(&self, t: &TenantId) -> Result<i64> {
        self.0.count(t).await
    }
}
