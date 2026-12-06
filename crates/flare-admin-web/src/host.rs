//! What the platform handlers need from the host beyond [`AdminHost`]: the parts the host
//! composes itself (task registry, file storage, the adapters it wires with tenant-parent guards
//! and its own setting defaults).
use flare_admin_http::AdminHost;
use flare_admin_kernel::api::scheduler::{application::Registry, infrastructure::Postgres as Jobs};

/// The host's request state as the platform handlers use it. Every adapter is built over
/// [`AdminHost::pool`], so a query route stays on the read-only pool.
pub trait PlatformHost: AdminHost {
    /// The registered task handlers jobs may name.
    fn tasks(&self) -> &Registry;
    /// Where file contents live (PostgreSQL or the optional S3 adapter).
    fn file_bytes(&self) -> &flare_admin_files::api::BytesStore;
    /// The tenancy context with the host's tenant hook.
    fn tenants(&self) -> flare_admin_tenancy::api::Postgres;
    /// Settings reads with the host's defaults (product name, sign-in text).
    fn settings(
        &self,
    ) -> flare_admin_settings::api::QueryHandler<flare_admin_settings::api::Postgres>;
    /// Settings writes, guarded by the tenant parent.
    fn settings_commands(
        &self,
    ) -> flare_admin_settings::api::CommandHandler<flare_admin_settings::api::Writer>;
    /// Login-domain writes, guarded by the tenant parent.
    fn login_domain_commands(
        &self,
    ) -> flare_admin_iam::api::login_domains::CommandHandler<flare_admin_iam::api::Writer>;
    /// The host's message catalogs; dictionary options answer in the request's language.
    fn localizer(&self) -> &flare_admin_http::Localizer;
    /// The job repository with the tenant fence and run evidence.
    fn job_repository(&self) -> Jobs;

    fn notices(&self) -> flare_admin_notices::api::Postgres {
        flare_admin_notices::api::Postgres {
            pool: self.pool().clone(),
        }
    }
    fn login_domains(
        &self,
    ) -> flare_admin_iam::api::login_domains::QueryHandler<
        flare_admin_iam::api::login_domains::Postgres,
    > {
        flare_admin_iam::api::login_domains::QueryHandler(
            flare_admin_iam::api::login_domains::Postgres {
                pool: self.pool().clone(),
            },
        )
    }
}
