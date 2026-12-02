#![allow(
    clippy::too_many_arguments,
    reason = "IAM adapter signatures retain explicit optional profile fields; new modules use input DTOs"
)]
//! Identity and access management context.
//!
//! | Layer | Contents |
//! |-------|----------|
//! | [`domain`] | Tenant/user/permission values, IAM errors, DTOs, repository and cache ports, staff identity |
//! | [`application`] | RBAC and identity command/query handlers, [`application::IamService`] |
//! | [`infrastructure`] | PostgreSQL repositories, captcha, token provider |
pub mod application;
pub mod domain;
pub mod infrastructure;

pub use domain::context::IamSubject;
pub use domain::error::{
    IamCoreError, IamErrorBuilder, IamErrorCategory, IamErrorCode, IamLocalizedError, IamResult,
};
