//! Public face of this context: the only paths other crates may use (layout §3 C13).
pub use crate::application::commands::{CommandHandler, UploadFile};
pub use crate::application::queries::QueryHandler;
#[cfg(feature = "s3")]
pub use crate::infrastructure::Cleanup;
pub use crate::infrastructure::{BytesStore, Postgres};

#[cfg(feature = "s3")]
pub const S3_SCHEMA: &str = include_str!("../resources/s3-schema.sql");
#[cfg(feature = "s3")]
pub const S3_SEEDS: &str = include_str!("../resources/s3-seeds.sql");

/// This context's part of the initial model (its schemas, tables, functions and grants). The
/// host's initializer runs every context's `SCHEMA` in dependency order in one transaction.
pub const SCHEMA: &str = include_str!("../resources/schema.sql");
