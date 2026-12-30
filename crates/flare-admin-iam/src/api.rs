//! Public face of this context: the only paths other context crates may use (layout §3 C13).

pub use crate::application::commands::ChangePasswordCommand;
pub use crate::application::commands::SavePermissionCommand;
pub use crate::application::handlers::command::crypto::hash_password;
pub use crate::application::handlers::command::crypto::random_password;
pub use crate::application::handlers::command::crypto::verify_password;
pub use crate::application::handlers::command::rbac::dto::PreparedTenantInitialAdmin;
pub use crate::application::handlers::command::rbac::dto::TenantDto;
pub use crate::application::handlers::command::rbac::dto::TenantInitialAdminPayload;
pub use crate::application::handlers::command::rbac::initial_admin::InitialAdminPassword;
pub use crate::application::handlers::command::rbac::initial_admin::PreparedInitialAdmin;
pub use crate::application::handlers::command::rbac::initial_admin::prepare_initial_admin;
pub use crate::application::jobs::IamRetention;
pub use crate::application::jobs::RoleBundlePublish;
pub use crate::domain::Actor;
pub use crate::domain::Login;
pub use crate::domain::LoginPolicy;
pub use crate::domain::Profile;
pub use crate::domain::aggregate::bootstrap::Mode;
pub use crate::domain::aggregate::jit::JitDecision;
pub use crate::domain::aggregate::jit::JitElevation;
pub use crate::domain::aggregate::login_domains::AppMode;
pub use crate::domain::aggregate::login_domains::Deployment;
pub use crate::domain::aggregate::login_domains::DomainBinding;
pub use crate::domain::aggregate::login_domains::normalize_host;
pub use crate::domain::aggregate::mfa::{Authenticator, MFA_FRESHNESS_MS};
pub use crate::domain::aggregate::rbac::builtin_roles::PermissionFacts;
pub use crate::domain::aggregate::rbac::builtin_roles::ScopeType;
pub use crate::domain::aggregate::rbac::permission_catalog::{
    Entry as PermissionEntry, PermissionCatalog,
};
pub use crate::domain::aggregate::rbac::role_binding::BindingScope;
pub use crate::domain::aggregate::rbac::tenant_permission_pool_forbidden_code;
pub use crate::domain::aggregate::refresh_lifetime::RefreshLifetime;
pub use crate::domain::aggregate::staff_authority::StaffAuthority;
pub use crate::domain::aggregate::staff_management::CreateEmployee;
pub use crate::domain::aggregate::staff_management::NewBinding;
pub use crate::domain::aggregate::staff_management::RoleDefinition;
pub use crate::domain::aggregate::staff_management::UpdateEmployee;
pub use crate::domain::aggregate::staff_management::*;
pub use crate::domain::aggregate::staff_preferences::StaffPreferences;
pub use crate::domain::aggregate::staff_session::StaffResources;
pub use crate::domain::aggregate::staff_session::StaffSessionIdentity;
pub use crate::domain::aggregate::staff_session::StaffSessionSigner;
pub use crate::domain::aggregate::staff_session::StaffSessionVerifier;
pub use crate::domain::aggregate::staff_session::VerifiedStaffSession;
pub use crate::domain::fingerprint;
pub use crate::domain::ports::CaptchaProvider;
pub use crate::domain::ports::IamHost;
pub use crate::domain::ports::ProjectionOutbox;
pub use crate::domain::ports::RetentionPort;
pub use crate::domain::ports::RoleBundlePublisher;
pub use crate::domain::ports::{NoRoleGrants, RoleGrants};
pub use crate::domain::read_repo::IdentityReadModel;
pub use crate::domain::write_repo::StaffSessionStore;
pub use crate::error::IamErrorCode;
pub use crate::infrastructure::Postgres;
pub use crate::infrastructure::adapters::captcha_http::{Captcha, CaptchaConfig};
pub use crate::infrastructure::adapters::mfa_cipher_aes::MfaCipher;
pub use crate::infrastructure::postgres_read::staff_presentation::referenced_scoped_staff;
pub use crate::infrastructure::postgres_write::bound_staff_sessions::BoundStaffSessions;
pub use crate::infrastructure::postgres_write::bound_staff_sessions::IssuedSession;
pub use crate::infrastructure::postgres_write::bound_staff_sessions::break_glass::Policy;
pub use crate::infrastructure::postgres_write::bound_staff_sessions::command_assurance::CommandAssurance;
pub use crate::infrastructure::postgres_write::bound_staff_sessions::mfa::LoginChallenge;
pub use crate::infrastructure::postgres_write::bound_staff_sessions::mfa::LoginOutcome;
pub use crate::infrastructure::postgres_write::id_lease::initialize;
pub use crate::infrastructure::postgres_write::login_domains::TenantParentGuard;
pub use crate::infrastructure::postgres_write::login_domains::Writer;
pub use crate::infrastructure::postgres_write::rbac::overview::employees_in_tx;
pub use crate::infrastructure::postgres_write::rbac::pg::role_bindings::lock_tenant_role;
pub use crate::infrastructure::postgres_write::rbac::pg::role_bindings::require_resource_permission;
pub use crate::infrastructure::postgres_write::rbac::pg::role_bindings::revoke_role_access_tokens;
pub use crate::infrastructure::postgres_write::rbac::pg::role_bindings::revoke_tenant_access;
pub use crate::infrastructure::postgres_write::rbac::pg::role_bindings::staff_authority;
pub use crate::infrastructure::postgres_write::rbac::pg::tenant_provisioner::ProvisionedTenantStaff;
pub use crate::infrastructure::postgres_write::rbac::pg::tenant_provisioner::TenantProvisioner;
pub use crate::infrastructure::postgres_write::rbac::pg::tenant_provisioner::complete_existing_roles;
pub use crate::infrastructure::postgres_write::rbac::pg::tenant_provisioner::owner_password_matches;
pub use crate::infrastructure::postgres_write::retention::prune_login_attempts;
pub use crate::infrastructure::postgres_write::retention::prune_role_change_events;
pub use crate::infrastructure::postgres_write::retention::prune_staff_sessions;
pub use crate::infrastructure::postgres_write::role_bundle::IamKeys;
pub use crate::infrastructure::postgres_write::role_bundle::RoleBundleTransaction;
pub use crate::infrastructure::postgres_write::staff_mail::MailConfig;
pub use crate::infrastructure::postgres_write::staff_mail::SmtpConfig;
pub use crate::infrastructure::postgres_write::staff_mail::SmtpDelivery;
pub use crate::infrastructure::postgres_write::staff_mail::StaffMail;
pub use crate::infrastructure::postgres_write::staff_management::{
    StaffManagementCommandHandler, StaffManagementQueryHandler,
};

pub mod authorization_snapshot {
    pub use crate::domain::aggregate::authorization_snapshot::{
        AuthorizationSnapshot, AuthorizationVersion, CredentialResource, PersonalTokenDigest,
        ResourceCredentialScope, SessionRevocations, SubjectGrant,
    };
}

pub mod handlers {
    pub use crate::application::handlers::command::CommandHandler;
    pub use crate::application::handlers::query::QueryHandler;
}

pub mod initialization {
    pub use crate::infrastructure::postgres_write::initialization::InitializedAdministrator;
    pub use crate::infrastructure::postgres_write::initialization::initialize;
    pub use crate::infrastructure::postgres_write::initialization::require_initialized;
}

pub mod login_domains {
    pub use crate::application::handlers::command::login_domains::command::CommandHandler;
    pub use crate::application::handlers::command::login_domains::query::QueryHandler;
    pub use crate::infrastructure::postgres_write::login_domains::Postgres;
}

pub mod permission_catalog {
    pub use crate::domain::aggregate::rbac::permission_catalog::{
        CatalogControlledTransition, CatalogMetadataRotation, CatalogRotationOutcome,
        CatalogRouteDelta, CatalogRouteEntry,
    };
    pub use crate::infrastructure::postgres_write::rbac::pg::permission_catalog::DIGEST_SELECT;
    pub use crate::infrastructure::postgres_write::rbac::pg::permission_catalog::sync;
    pub use crate::infrastructure::postgres_write::rbac::pg::permission_catalog::sync_in_transaction;
    pub use crate::infrastructure::postgres_write::rbac::pg::permission_catalog::validate;
    pub use crate::infrastructure::postgres_write::rbac::pg::permission_catalog::{
        apply_controlled_transition, rotate_metadata, validate_metadata_predecessor,
        validate_transition_predecessor, validate_with_assignments,
    };
}

pub mod role_bindings {
    pub use crate::infrastructure::postgres_write::rbac::pg::role_bindings::extended_authority;
    pub use crate::infrastructure::postgres_write::rbac::pg::role_bindings::grant;
    pub use crate::infrastructure::postgres_write::rbac::pg::role_bindings::revoke;
    pub use crate::infrastructure::postgres_write::rbac::pg::role_bindings::seed_new_defaults;
    pub use crate::infrastructure::postgres_write::rbac::pg::role_bindings::staff_authority;
}

pub mod role_bundle {
    pub use crate::infrastructure::postgres_write::role_bundle::compile;
    pub use crate::infrastructure::postgres_write::role_bundle::publish;
}

pub mod staff_sessions {
    pub use crate::application::handlers::command::staff_sessions::PAT_DEFAULT_TTL_DAYS;
    pub use crate::application::handlers::command::staff_sessions::PAT_MAX_TTL_DAYS;
    pub use crate::application::handlers::command::staff_sessions::PAT_NAME_MAX;
    pub use crate::application::handlers::command::staff_sessions::PAT_PREFIX;
    pub use crate::application::handlers::command::staff_sessions::StaffSessionQueries;
    pub use crate::application::handlers::command::staff_sessions::new_personal_token;
    pub use crate::application::handlers::command::staff_sessions::random_nonce;
}
pub use crate::IamCoreError;

/// This context's part of the initial model (its schemas, tables, functions and grants). The
/// host's initializer runs every context's `SCHEMA` in dependency order in one transaction.
pub const SCHEMA: &str = include_str!("../resources/schema.sql");
/// This context's system rows, run after every `SCHEMA`.
pub const SEEDS: &str = include_str!("../resources/seeds.sql");
