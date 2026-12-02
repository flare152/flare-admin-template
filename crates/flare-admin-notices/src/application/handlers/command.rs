use crate::domain::Announcement;
use crate::domain::NewAnnouncement;
use crate::domain::write_repo::AnnouncementRepository;
use flare_admin_kernel::Result;
pub struct CommandHandler<R>(pub R);
impl<R: AnnouncementRepository> CommandHandler<R> {
    pub async fn create(
        &self,
        input: NewAnnouncement,
        actor: &str,
        now: i64,
    ) -> Result<Announcement> {
        let a = Announcement::from_input(String::new(), input, actor, now)?;
        self.0.upsert(&a).await
    }
    pub async fn update(
        &self,
        id: &str,
        input: NewAnnouncement,
        actor: &str,
        now: i64,
    ) -> Result<Announcement> {
        let existing = self
            .0
            .get(id)
            .await?
            .ok_or(flare_admin_kernel::Error::NotFound)?;
        let mut a = Announcement::from_input(existing.id, input, &existing.created_by, now)?;
        a.created_at = existing.created_at;
        let _ = actor;
        self.0.upsert(&a).await
    }
    pub async fn delete(&self, id: &str) -> Result<()> {
        self.0.delete(id).await
    }
}
