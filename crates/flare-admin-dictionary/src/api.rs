//! Public face of this context: the only paths other crates may use (layout §3 C13).
pub use crate::application::DictionaryFilter;
pub use crate::application::commands::{CommandHandler, SaveDictionary};
pub use crate::application::queries::QueryHandler;
pub use crate::domain::{CategoryInput, Input};
pub use crate::infrastructure::Postgres;

/// This context's part of the initial model (its schemas, tables, functions and grants). The
/// host's initializer runs every context's `SCHEMA` in dependency order in one transaction.
pub const SCHEMA: &str = include_str!("../resources/schema.sql");
