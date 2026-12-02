//! Platform audit context: operations recorded before a mutation runs, their completion, and the
//! read-only operation log query.
extern crate self as flare_admin_audit;

pub mod api;
pub mod application;
pub mod domain;
pub mod infrastructure;
