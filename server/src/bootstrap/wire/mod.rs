//! Composition of the contexts: one module per context, plus the scheduler's job table and the
//! detached follow-ups. Cross-context adapters live in `infrastructure::adapters`.

pub(crate) mod audit;
pub(crate) mod iam;
pub(crate) mod kernel;
pub mod pools;
pub mod scheduler;
