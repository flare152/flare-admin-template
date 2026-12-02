//! IAM context: staff identity (sessions, MFA, JIT, break-glass, recovery mail), RBAC (built-in
//! roles, role bindings, the permission catalog), login domains and the bootstrap report.
extern crate self as flare_admin_iam;

pub mod api;
pub mod application;
pub mod domain;
pub mod error;
pub mod infrastructure;

pub use error::{
    IamCoreError, IamErrorBuilder, IamErrorCategory, IamErrorCode, IamLocalizedError, IamResult,
};
