//! A host for the crate's own tests: no database is reached (the pool points at a closed port),
//! the deployment's only entry host skips the realm lookup, and credentials come from the
//! sources a test installs.
use crate::{
    error::ApiError,
    guard::client_ip::TrustedProxies,
    host::{AdminHost, CredentialSource, LoginSettings},
    iam::session::{Authenticated, Credential, StaffKeys},
};
use axum::http::{HeaderMap, Method};
use flare_admin_iam::api::{
    Actor, AppMode, Captcha, Deployment, IamHost, NoRoleGrants, PermissionCatalog,
};
use flare_admin_kernel::api::{TenantId, resources::NoResources};
use std::sync::Arc;

pub const ENTRY: &str = "admin.example";
pub const SESSION: &str = "4f1c3e2a-9a43-4c6e-8a0b-0d1f2e3c4b5a";

#[derive(Clone)]
pub struct FakeHost {
    pool: sqlx::PgPool,
    keys: Arc<StaffKeys>,
    proxies: TrustedProxies,
    deployment: Deployment,
    captcha: Captcha,
    iam: IamHost,
    pub sources: Vec<Arc<dyn CredentialSource<FakeHost>>>,
    /// The id `request_correlation` proves, or the refusal it answers with.
    pub correlation: Option<Result<String, ApiError>>,
    /// What `replay_scope` decides.
    pub replay: Option<Result<Option<TenantId>, ApiError>>,
}

impl FakeHost {
    pub fn new(sources: Vec<Arc<dyn CredentialSource<FakeHost>>>) -> Self {
        let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        Self {
            pool: sqlx::postgres::PgPoolOptions::new()
                .max_connections(1)
                .connect_lazy("postgres://fixture@127.0.0.1:1/fixture")
                .unwrap(),
            keys: Arc::new(StaffKeys::from_signing_key("iam-1", &key).unwrap()),
            proxies: TrustedProxies::default(),
            deployment: Deployment {
                mode: AppMode::Multi,
                default_tenant_code: "fixture".into(),
                entry_hosts: vec![ENTRY.into()],
            },
            captcha: Captcha::default(),
            iam: IamHost {
                catalog: Arc::new(
                    PermissionCatalog::parse(include_str!(
                        "../../../contracts/admin/permissions.catalog.json"
                    ))
                    .unwrap(),
                ),
                resources: Arc::new(NoResources),
                grants: Arc::new(NoRoleGrants),
            },
            sources,
            correlation: None,
            replay: None,
        }
    }
}

impl AdminHost for FakeHost {
    fn pool(&self) -> &sqlx::PgPool {
        &self.pool
    }
    fn staff_keys(&self) -> &StaffKeys {
        &self.keys
    }
    fn trusted_proxies(&self) -> &TrustedProxies {
        &self.proxies
    }
    fn deployment(&self) -> &Deployment {
        &self.deployment
    }
    fn captcha(&self) -> &Captcha {
        &self.captcha
    }
    fn iam_host(&self) -> &IamHost {
        &self.iam
    }
    async fn login_settings(&self, _tenant: Option<&str>) -> Result<LoginSettings, ApiError> {
        Ok(LoginSettings {
            site_name: "Fixture".into(),
            ..Default::default()
        })
    }
    fn credential_sources(&self) -> &[Arc<dyn CredentialSource<Self>>] {
        &self.sources
    }
    fn request_correlation(
        &self,
        _headers: &HeaderMap,
        _method: &Method,
        _uri: &str,
    ) -> Result<Option<String>, ApiError> {
        self.correlation.clone().transpose()
    }
    async fn replay_scope(
        &self,
        _actor: &Actor,
        _params: &[(String, String)],
    ) -> Option<Result<Option<TenantId>, ApiError>> {
        self.replay.clone()
    }
}

pub fn actor(id: &str, tenant: Option<&str>) -> Actor {
    Actor {
        id: id.into(),
        name: format!("staff {id}"),
        tenant_id: tenant.map(str::to_owned),
        role: "staff".into(),
        must_change_password: false,
    }
}

/// Authenticates a request whose `x-fixture-ctx` is `staff`, as a gateway would.
pub struct Accepting;
#[async_trait::async_trait]
impl CredentialSource<FakeHost> for Accepting {
    async fn authenticate(
        &self,
        _host: &FakeHost,
        headers: &HeaderMap,
    ) -> Option<Result<Authenticated, ApiError>> {
        (headers.get("x-fixture-ctx")? == "staff").then(|| {
            Ok(Authenticated {
                actor: actor("101", None),
                credential: Credential::Host {
                    credential_id: Some(format!("session:{SESSION}")),
                    request_id: Some("carried-1".into()),
                },
            })
        })
    }
}

/// Never recognizes a request; counts how often it was asked.
#[derive(Default)]
pub struct Declining(pub std::sync::atomic::AtomicUsize);
impl Declining {
    pub fn asked(&self) -> usize {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}
#[async_trait::async_trait]
impl CredentialSource<FakeHost> for Declining {
    async fn authenticate(
        &self,
        _host: &FakeHost,
        _headers: &HeaderMap,
    ) -> Option<Result<Authenticated, ApiError>> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        None
    }
}

/// Refuses every request that carries `x-fixture-ctx` at all.
pub struct Rejecting;
#[async_trait::async_trait]
impl CredentialSource<FakeHost> for Rejecting {
    async fn authenticate(
        &self,
        _host: &FakeHost,
        headers: &HeaderMap,
    ) -> Option<Result<Authenticated, ApiError>> {
        headers
            .contains_key("x-fixture-ctx")
            .then(|| Err(ApiError::unauthorized()))
    }
}

pub async fn public() -> &'static str {
    "public"
}
