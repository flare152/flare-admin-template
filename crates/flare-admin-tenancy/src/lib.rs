//! Tenants: who they are, who may act on them, and the parent fences other contexts lock
//! before writing a tenant's children.
extern crate self as flare_admin_tenancy;
pub mod api;
pub mod application;
pub mod domain;
pub mod infrastructure;
