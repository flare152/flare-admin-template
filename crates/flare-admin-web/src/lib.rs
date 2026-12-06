//! HTTP adapters of the template's platform contexts (layout §3 C3): thin handlers that take the
//! Actor, call one context handler through its `api` and map the answer. They are generic over
//! the host's state through [`PlatformHost`], so a host mounts [`platform_routes`] and
//! [`catalog_routes`] next to the IAM tables of `flare-admin-http` without copying handlers.
//! Business modules (`modules/`) bring their own tables; nothing here depends on them.
pub mod audit;
pub mod dictionary;
pub mod files;
mod host;
pub mod jobs;
pub mod notices;
mod routes;
pub mod settings;
pub mod tenancy;

pub use host::PlatformHost;
pub use routes::{catalog_routes, platform_routes};
