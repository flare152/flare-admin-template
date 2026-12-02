//! Write side of the announcements context.
use super::Announcement;
use async_trait::async_trait;
use flare_admin_kernel::Result;

#[async_trait]
pub trait AnnouncementRepository: Send + Sync {
    /// Inserts when the id is empty, otherwise replaces; returns the stored row.
    async fn upsert(&self, a: &Announcement) -> Result<Announcement>;
    async fn delete(&self, id: &str) -> Result<()>;
    async fn get(&self, id: &str) -> Result<Option<Announcement>>;
}
