use super::*;
pub struct QueryHandler<R>(pub R);
impl<R: FileReadModel> QueryHandler<R> {
    pub async fn list(&self, t: &TenantId, p: Page) -> Result<Value> {
        self.0.list(t, p).await
    }
    pub async fn detail(&self, t: &TenantId, id: &str) -> Result<Value> {
        self.0.detail(t, id).await
    }
    pub async fn download(&self, t: &TenantId, id: &str) -> Result<Download> {
        self.0.download(t, id).await
    }
}
