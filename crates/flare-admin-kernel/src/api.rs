//! Public face of the shared kernel: what contexts and the server use. The kernel is not a
//! bounded context (layout §3 C1); this lists its shared contracts and infrastructure modules.
pub use crate::{Error, InTx, Page, Paged, Result, TenantId, required};
pub use crate::{
    crypto, fault, ids, jobs, jwt, localization, persistence, resources, scheduler, snowflake,
    stated_reason, time_ms,
};
