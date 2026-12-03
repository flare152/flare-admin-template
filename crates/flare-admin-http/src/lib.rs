//! The admin template's generic HTTP layer, as a library a host builds its Management API on:
//! the one route table type, the access guard (staff session or host credential, CSRF
//! double-submit, permission, audit reason, request audit), idempotent commands, client IP behind
//! trusted proxies, response localization, and the staff-session and IAM routes.
//!
//! A host implements [`AdminHost`] on its state, lists its rows next to [`iam_routes`] and mounts
//! them with [`router`]. The crate reaches the kernel, IAM and audit only through their `api` and
//! executes no SQL of its own.
pub mod error;
pub mod guard;
pub mod host;
pub mod iam;
pub mod route;

pub use error::{ApiError, ApiResult, Envelope, ok};
pub use flare_admin_iam::api::Actor;
pub use guard::localization::Localizer;
pub use host::{AdminHost, CredentialSource, LoginSettings};
pub use iam::session::{Authenticated, Credential, StaffKeys};
pub use iam::{iam_routes, session_routes, staff_routes};
pub use route::{Access, Flag, Kind, Route, route_catalog, router};

#[cfg(test)]
mod testing;
