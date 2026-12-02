//! Public face of this context: the only paths other crates may use (layout §3 C13).
pub use crate::application::DictionaryFilter;
pub use crate::application::commands::{CommandHandler, SaveDictionary};
pub use crate::application::queries::QueryHandler;
pub use crate::domain::{CategoryInput, Input};
pub use crate::infrastructure::Postgres;
