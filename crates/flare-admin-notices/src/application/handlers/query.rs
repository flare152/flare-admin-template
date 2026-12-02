use crate::domain::Announcement;
use crate::domain::read_repo::AnnouncementReadModel;
use flare_admin_kernel::{Page, Result};
use serde_json::Value;
pub struct QueryHandler<M>(pub M);
impl<M: AnnouncementReadModel> QueryHandler<M> {
    pub async fn list(&self, page: Page) -> Result<Value> {
        self.0.list(page).await
    }
    pub async fn get(&self, id: &str) -> Result<Announcement> {
        self.0
            .get(id)
            .await?
            .ok_or(flare_admin_kernel::Error::NotFound)
    }
    pub async fn visible(&self, tenant: Option<&str>, now: i64) -> Result<Vec<Announcement>> {
        self.0.visible(tenant, now).await
    }
    pub async fn exists_for(&self, tenant: &str, title: &str) -> Result<bool> {
        self.0.exists_for(tenant, title).await
    }
}
