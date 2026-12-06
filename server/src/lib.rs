pub mod bootstrap;
pub mod interface;

use axum::{Router, extract::State, http::StatusCode, middleware, routing::get};
use sqlx::PgPool;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub file_bytes: flare_admin_files::api::BytesStore,
    pub trusted_proxies: flare_admin_http::guard::client_ip::TrustedProxies,
    pub deployment: flare_admin_iam::api::Deployment,
    pub captcha: flare_admin_iam::api::Captcha,
    pub tasks: flare_admin_kernel::api::scheduler::application::Registry,
    /// Cookie staff session keys (`FLARE_IAM_SIGNING_KEY`): the only staff login.
    pub staff_keys: Arc<flare_admin_http::StaffKeys>,
    /// What this host injects into IAM (its permission catalog and extension ports).
    pub iam: flare_admin_iam::api::IamHost,
    /// Staff credentials this host verifies itself, ahead of the cookie and personal token. The
    /// template has none.
    pub credential_sources: Vec<Arc<dyn flare_admin_http::CredentialSource<AppState>>>,
}
impl AppState {
    pub fn tenants(&self) -> flare_admin_tenancy::api::Postgres {
        flare_admin_tenancy::api::Postgres::new(
            self.pool.clone(),
            self.staff_keys.projection_keys.clone(),
            self.iam.clone(),
            Arc::new(flare_admin_tenancy::api::NoTenantHook),
        )
    }
}

impl flare_admin_http::AdminHost for AppState {
    fn pool(&self) -> &PgPool {
        &self.pool
    }
    fn staff_keys(&self) -> &flare_admin_http::StaffKeys {
        &self.staff_keys
    }
    fn trusted_proxies(&self) -> &flare_admin_http::guard::client_ip::TrustedProxies {
        &self.trusted_proxies
    }
    fn deployment(&self) -> &flare_admin_iam::api::Deployment {
        &self.deployment
    }
    fn captcha(&self) -> &flare_admin_iam::api::Captcha {
        &self.captcha
    }
    fn iam_host(&self) -> &flare_admin_iam::api::IamHost {
        &self.iam
    }
    fn credential_sources(&self) -> &[Arc<dyn flare_admin_http::CredentialSource<Self>>] {
        &self.credential_sources
    }
    async fn login_settings(
        &self,
        tenant: Option<&str>,
    ) -> Result<flare_admin_http::LoginSettings, flare_admin_http::ApiError> {
        sign_in_settings(
            bootstrap::wire::kernel::settings(self)
                .get(tenant)
                .await?
                .effective,
        )
    }
}

impl flare_admin_web::PlatformHost for AppState {
    fn tasks(&self) -> &flare_admin_kernel::api::scheduler::application::Registry {
        &self.tasks
    }
    fn file_bytes(&self) -> &flare_admin_files::api::BytesStore {
        &self.file_bytes
    }
    fn tenants(&self) -> flare_admin_tenancy::api::Postgres {
        AppState::tenants(self)
    }
    fn settings(
        &self,
    ) -> flare_admin_settings::api::QueryHandler<flare_admin_settings::api::Postgres> {
        bootstrap::wire::kernel::settings(self)
    }
    fn settings_commands(
        &self,
    ) -> flare_admin_settings::api::CommandHandler<flare_admin_settings::api::Writer> {
        bootstrap::wire::kernel::settings_commands(self)
    }
    fn login_domain_commands(
        &self,
    ) -> flare_admin_iam::api::login_domains::CommandHandler<flare_admin_iam::api::Writer> {
        bootstrap::wire::kernel::login_domain_commands(self)
    }
    fn localizer(&self) -> &flare_admin_http::Localizer {
        interface::http::localization::localizer()
    }
    fn job_repository(&self) -> flare_admin_kernel::api::scheduler::infrastructure::Postgres {
        bootstrap::wire::kernel::job_repository(self.pool.clone())
    }
}

/// The settings context's effective values as the HTTP layer's sign-in settings: the fields it
/// reads are typed there, the rest of the sign-in page's fields travel in `extra`.
fn sign_in_settings(
    effective: flare_admin_settings::api::Effective,
) -> Result<flare_admin_http::LoginSettings, flare_admin_http::ApiError> {
    serde_json::from_value(serde_json::json!(effective)).map_err(|error| {
        tracing::error!(%error, "sign-in settings do not fit LoginSettings");
        flare_admin_kernel::api::Error::Unavailable.into()
    })
}

/// Permission codes that never enter a tenant permission pool: platform-only menu roots, tenant
/// creation and platform notices. They become the catalog's `platform_only_roots`.
pub const PLATFORM_ONLY_PERMISSION_CODES: &[&str] = &[
    flare_admin_tenancy::api::TENANTS_CREATE,
    "platform",
    "admin:notices",
];

/// The Management API: the route table plus the unrouted probes. Queries run on `reader`.
pub fn router(state: AppState, reader: PgPool) -> Router {
    let read = AppState {
        pool: reader,
        ..state.clone()
    };
    flare_admin_http::router(&interface::http::routes::routes(), state.clone(), read)
        .merge(probes().with_state(state))
        .layer(axum::extract::DefaultBodyLimit::max(1024 * 1024))
        .layer(middleware::from_fn_with_state(
            interface::http::localization::localizer().clone(),
            flare_admin_http::guard::localization::response_language,
        ))
}

/// Worker-only processes expose probes, never Management routes. Readiness is
/// local to the control database, not dependent on IM Server/Core availability.
pub fn probes() -> Router<AppState> {
    Router::new()
        .route(
            "/health",
            get(|| async { axum::Json(serde_json::json!({"status":"ok"})) }),
        )
        .route(
            "/ready",
            get(|State(s): State<AppState>| async move {
                match tokio::time::timeout(
                    std::time::Duration::from_secs(2),
                    sqlx::query("SELECT 1").execute(&s.pool),
                )
                .await
                {
                    Ok(Ok(_)) => Ok("ready"),
                    _ => Err(StatusCode::SERVICE_UNAVAILABLE),
                }
            }),
        )
}

#[cfg(test)]
mod tests {
    /// `GET /auth/options` publishes the settings unchanged and `/me` reads the typed fields.
    #[test]
    fn sign_in_settings_keep_every_effective_field() {
        let effective = flare_admin_settings::api::Effective::from(
            crate::bootstrap::wire::kernel::settings_defaults(),
        );
        let expected = serde_json::json!(effective);
        let settings = super::sign_in_settings(effective).unwrap();
        assert_eq!(serde_json::json!(settings), expected);
        assert_eq!(settings.site_name, expected["site_name"]);
        assert_eq!(
            serde_json::json!(settings.site_name_i18n),
            expected["site_name_i18n"]
        );
        assert!(settings.extra.contains_key("login_title"));
        assert!(!settings.extra.contains_key("captcha_enabled"));
    }
}
