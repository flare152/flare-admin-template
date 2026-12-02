//! Public face of this context: the only paths other crates may use (layout §3 C13).
pub use crate::application::commands::{CommandHandler, UploadFile};
pub use crate::application::queries::QueryHandler;
pub use crate::infrastructure::Postgres;
