//! Public face of this context: the only paths other context crates may use (layout §3 C13).

pub mod jobs {
    pub use crate::infrastructure::postgres_read::jobs::Evidence;
    pub use crate::infrastructure::postgres_read::jobs::scoped;
    pub use crate::infrastructure::postgres_read::jobs::{current, effect};
}

pub mod transaction {
    pub use crate::infrastructure::postgres_write::transaction::{
        Change, WriteContext, break_glass_login, identity_effect, record, record_change,
        record_current, staff_command_assurance_effect, staff_mail_delivery, staff_mail_effect,
        staff_mfa_effect,
    };
}
pub use crate::application::handlers::command::CommandHandler;
pub use crate::application::handlers::query::QueryHandler;
pub use crate::domain::Completion;
pub use crate::domain::Operation;
pub use crate::domain::events::Event;
pub use crate::domain::events::EventActor;
pub use crate::domain::read_repo::AuditFilter;
pub use crate::infrastructure::Postgres;
pub use crate::infrastructure::postgres_read::overview::operations_in_tx;
pub use crate::infrastructure::postgres_write::events::Filter;
pub use crate::infrastructure::postgres_write::events::{ResourceScope, Store};
pub use crate::infrastructure::postgres_write::transaction::WriteContext;
pub use crate::infrastructure::postgres_write::transaction::request_scope;

/// This context's part of the initial model (its schemas, tables, functions and grants). The
/// host's initializer runs every context's `SCHEMA` in dependency order in one transaction.
pub const SCHEMA: &str = include_str!("../resources/schema.sql");
