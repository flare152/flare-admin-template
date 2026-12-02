use super::*;
pub struct QueryHandler<R>(pub R);
impl<R: JobReadModel> QueryHandler<R> {
    pub async fn list(&self, t: &TenantId, p: Page) -> Result<Value> {
        self.0.list(t, p).await
    }
    pub async fn detail(&self, t: &TenantId, id: &str) -> Result<Value> {
        self.0.detail(t, id).await
    }
    pub async fn runs(&self, t: &TenantId, id: &str, p: Page) -> Result<Value> {
        self.0.runs(t, id, p).await
    }
}
