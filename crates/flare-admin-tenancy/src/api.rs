//! Public face of this context: the only paths other context crates may use (layout §3 C13).
pub use crate::application::commands::{CreateTenantCommand, UpdateTenantCommand};
pub use crate::application::handlers::{TenantCommandHandler, TenantQueryHandler};
pub use crate::domain::Scope;
pub use crate::domain::aggregate::{
    CreateTenant, InitialOwner, TENANTS_CREATE, TENANTS_READ, TENANTS_UPDATE, UpdateTenant, code,
    name, request_key,
};
pub use crate::domain::ports::{NoTenantHook, TenantHook};
pub use crate::domain::read_repo::TenantReadModel;
pub use crate::domain::write_repo::TenantRepository;
pub use crate::infrastructure::Postgres;
pub use crate::infrastructure::tenant_parent::TenantParentError;

pub mod job_parent {
    pub use crate::infrastructure::job_parent::{
        JobParentError, lock_active_claim_candidate, lock_existing,
    };
}

pub mod tenant_parent {
    pub use crate::infrastructure::tenant_parent::lock_existing_tenant;
}

/// This context's part of the initial model (its schemas, tables, functions and grants). The
/// host's initializer runs every context's `SCHEMA` in dependency order in one transaction.
pub const SCHEMA: &str = include_str!("../resources/schema.sql");
