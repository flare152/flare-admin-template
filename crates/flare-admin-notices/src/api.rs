//! Public face of this context: the only paths other context crates may use (layout §3 C13).

pub use crate::application::handlers::command::CommandHandler;
pub use crate::application::handlers::query::QueryHandler;
pub use crate::domain::Announcement;
pub use crate::domain::Audience;
pub use crate::domain::Level;
pub use crate::domain::NewAnnouncement;
pub use crate::domain::read_repo::AnnouncementReadModel;
pub use crate::domain::write_repo::AnnouncementRepository;
pub use crate::infrastructure::Postgres;

/// This context's part of the initial model (its schemas, tables, functions and grants). The
/// host's initializer runs every context's `SCHEMA` in dependency order in one transaction.
pub const SCHEMA: &str = include_str!("../resources/schema.sql");
