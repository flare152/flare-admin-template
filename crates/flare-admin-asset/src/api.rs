//! Public face of this context: the only paths other crates may use (layout §3 C13).
pub use crate::application::commands::CommandHandler;
pub use crate::application::queries::{QueryHandler, Record, RecordPage};
pub use crate::domain::Input;
pub use crate::infrastructure::Postgres;
