//! HTTP mechanics shared by flare admin services (a library, not a business context).
//!
//! | Module | Responsibility |
//! |--------|----------------|
//! | [`extract`] | Bearer token parsing, [`CallerExtractor`] / [`TokenToCaller`] (JWT `tenant_id`) |
//! | [`route_policy`] | Matching request paths against the in-memory route policy table |
//! | [`contract`] | Standard response envelope and i18n error payload |
//! | [`error`] | IAM error to HTTP status mapping |
pub mod contract;
pub mod error;
pub mod extract;
pub mod route_policy;

pub use extract::{
    CallerExtractor, CallerFuture, RbacJwtCaller, TokenToCaller, TokenToCallerFuture,
    bearer_token_from_headers, caller_extractor_from_bearer, hs256_caller_extractor,
};
pub use route_policy::{
    MatchedRoutePermission, http_route_path_matches, match_required_permission,
};
