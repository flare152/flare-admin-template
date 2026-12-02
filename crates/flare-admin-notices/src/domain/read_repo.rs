//! Read side of the announcements context.
use super::Announcement;
use async_trait::async_trait;
use flare_admin_kernel::{Page, Result};
use serde_json::Value;

#[async_trait]
pub trait AnnouncementReadModel: Send + Sync {
    async fn list(&self, page: Page) -> Result<Value>;
    async fn get(&self, id: &str) -> Result<Option<Announcement>>;
    /// Active announcements at `now` addressed to everyone or to `tenant` (platform: only "all").
    async fn visible(&self, tenant: Option<&str>, now: i64) -> Result<Vec<Announcement>>;
    /// Whether an active announcement with this exact title already targets the tenant.
    async fn exists_for(&self, tenant: &str, title: &str) -> Result<bool>;
}
