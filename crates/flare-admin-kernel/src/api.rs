//! Public face of the shared kernel: what contexts and the server use. The kernel is not a
//! bounded context (layout §3 C1); this lists its shared contracts and infrastructure modules.
pub use crate::{Error, InTx, Page, Paged, Result, TenantId, required};
pub use crate::{
    crypto, fault, ids, jobs, jwt, localization, persistence, resources, scheduler, snowflake,
    stated_reason, time_ms,
};

/// This context's part of the initial model (its schemas, tables, functions and grants). The
/// host's initializer runs every context's `SCHEMA` in dependency order in one transaction.
pub const SCHEMA: &str = include_str!("../resources/schema.sql");
/// This context's system rows, run after every `SCHEMA`.
pub const SEEDS: &str = include_str!("../resources/seeds.sql");
