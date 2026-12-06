//! Public face of this context: the only paths other crates may use (layout §3 C13).
pub use crate::application::commands::CommandHandler;
pub use crate::application::queries::{QueryHandler, Record, RecordPage};
pub use crate::domain::Input;
pub use crate::infrastructure::Postgres;

/// This context's part of the initial model (its schemas, tables, functions and grants). The
/// host's initializer runs every context's `SCHEMA` in dependency order in one transaction.
pub const SCHEMA: &str = include_str!("../resources/schema.sql");

/// This context's rows of the host's route table (method, path, handler, access, flags).
pub use crate::interface::routes;
