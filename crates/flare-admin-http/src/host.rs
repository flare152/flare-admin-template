//! What a host hands the HTTP layer: its state, through [`AdminHost`], and optionally its own
//! staff credentials, through [`CredentialSource`].
use crate::{
    error::ApiError, guard::client_ip::TrustedProxies, iam::session::Authenticated,
    iam::session::StaffKeys,
};
use axum::http::{HeaderMap, Method};
use flare_admin_iam::api::{Actor, Captcha, Deployment, IamHost};
use flare_admin_kernel::api::TenantId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::PgPool;
use std::{collections::BTreeMap, future::Future, sync::Arc};

/// The host's request state. [`crate::router`] takes two values of it: one over the write pool
/// for commands, the guard and idempotency, and one over the read-only pool for query routes, so
/// a query handler cannot reach a pool that writes.
pub trait AdminHost: Clone + Send + Sync + 'static {
    /// The pool this state was built over (the read-only pool on a query route).
    fn pool(&self) -> &PgPool;
    fn staff_keys(&self) -> &StaffKeys;
    fn trusted_proxies(&self) -> &TrustedProxies;
    fn deployment(&self) -> &Deployment;
    fn captcha(&self) -> &Captcha;
    fn iam_host(&self) -> &IamHost;

    /// The effective sign-in settings of a tenant (`None`: the platform's own).
    fn login_settings(
        &self,
        tenant: Option<&str>,
    ) -> impl Future<Output = Result<LoginSettings, ApiError>> + Send;

    /// Host credentials, tried in order before the staff cookie and the personal token.
    fn credential_sources(&self) -> &[Arc<dyn CredentialSource<Self>>] {
        &[]
    }

    /// A request id proved by something the host trusts (a signed hop header, say), never a
    /// bare client header. `Ok(None)`: the guard mints one. An error refuses the request.
    fn request_correlation(
        &self,
        _headers: &HeaderMap,
        _method: &Method,
        _uri: &str,
    ) -> Result<Option<String>, ApiError> {
        Ok(None)
    }

    /// An idempotent replay answers the stored response without running the handler, so the
    /// scope the handler would check is checked here. `params` are the matched path parameters.
    /// Return `Some` for a parameter the host owns (an application id, say): `Ok(tenant)` names
    /// the tenant the audit row is attributed to. `None` leaves the decision to the crate: a
    /// platform actor may replay a route without a scope or with a `{tenant_id}`, a tenant
    /// actor may not.
    fn replay_scope(
        &self,
        _actor: &Actor,
        _params: &[(String, String)],
    ) -> impl Future<Output = Option<Result<Option<TenantId>, ApiError>>> + Send {
        async { None }
    }
}

/// A tenant's effective sign-in settings. `GET /auth/options` publishes the whole value under
/// `settings` (the typed fields next to `extra`); sign-in, password mail and invitations read
/// `captcha_enabled`; `GET /me` copies `site_name` and `site_name_i18n`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LoginSettings {
    pub captcha_enabled: bool,
    pub site_name: String,
    /// `site_name` per language tag.
    pub site_name_i18n: BTreeMap<String, String>,
    /// Further fields the sign-in page shows (titles, descriptions), published as they are.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A staff credential the host verifies itself (a signed context from its own gateway, say).
#[async_trait::async_trait]
pub trait CredentialSource<S>: Send + Sync {
    /// `None` when the request carries none of this source's credentials, so the next source and
    /// then the cookie session and personal token are tried. `Some(Err)` refuses the request
    /// without trying anything else. The guard still applies the realm check, the route's
    /// permission and the mandatory password change to the actor returned; a host credential
    /// is [`crate::Credential::Host`], which skips the cookie CSRF check.
    async fn authenticate(
        &self,
        host: &S,
        headers: &HeaderMap,
    ) -> Option<Result<Authenticated, ApiError>>;
}

#[cfg(test)]
mod tests {
    use crate::{
        Credential,
        guard::access::authenticate,
        iam::session::interactive_sid,
        route::Route,
        testing::{Accepting, Declining, ENTRY, FakeHost, Rejecting, SESSION},
    };
    use axum::{
        Extension,
        body::Body,
        http::{HeaderMap, Request, StatusCode},
        response::Response,
    };
    use std::sync::Arc;
    use tower::ServiceExt;

    fn headers(context: Option<&str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("host", ENTRY.parse().unwrap());
        if let Some(context) = context {
            h.insert("x-fixture-ctx", context.parse().unwrap());
        }
        h
    }

    #[tokio::test]
    async fn a_source_that_authenticates_supplies_the_actor_and_credential() {
        let declining = Arc::new(Declining::default());
        let host = FakeHost::new(vec![declining.clone(), Arc::new(Accepting)]);
        let authenticated = authenticate(&host, &headers(Some("staff"))).await.unwrap();
        assert_eq!(declining.asked(), 1, "the earlier source was asked first");
        assert_eq!(authenticated.actor.id, "101");
        let Credential::Host {
            credential_id,
            request_id,
        } = &authenticated.credential
        else {
            panic!("a host credential");
        };
        assert_eq!(
            credential_id.as_deref(),
            Some(&*format!("session:{SESSION}"))
        );
        assert_eq!(request_id.as_deref(), Some("carried-1"));
        assert_eq!(interactive_sid(&authenticated.credential).unwrap(), SESSION);
    }

    #[tokio::test]
    async fn sources_that_decline_fall_through_to_the_personal_token() {
        let (first, second) = (
            Arc::new(Declining::default()),
            Arc::new(Declining::default()),
        );
        let host = FakeHost::new(vec![first.clone(), second.clone()]);
        // The token branch is the only one that reads the database: with the pool closed, a
        // well-formed personal token answers 503, which no source and no cookie check gives.
        crate::AdminHost::pool(&host).close().await;
        let mut h = headers(None);
        h.insert(
            "authorization",
            "Bearer flare_pat_unverifiable".parse().unwrap(),
        );
        let refused = authenticate(&host, &h).await.err().unwrap();
        assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!((first.asked(), second.asked()), (1, 1));
        // Nothing to present after every source declined: the anonymous refusal.
        let refused = authenticate(&host, &headers(None)).await.err().unwrap();
        assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
        assert_eq!((first.asked(), second.asked()), (2, 2));
    }

    #[tokio::test]
    async fn a_source_that_rejects_ends_authentication() {
        let later = Arc::new(Declining::default());
        let host = FakeHost::new(vec![
            Arc::new(Rejecting),
            later.clone(),
            Arc::new(Accepting),
        ]);
        let refused = authenticate(&host, &headers(Some("staff")))
            .await
            .err()
            .unwrap();
        assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
        assert_eq!(later.asked(), 0, "a refusal asks no later source");
        // Without the header every source declines and the request carries no other credential.
        assert!(authenticate(&host, &headers(None)).await.is_err());
        assert_eq!(later.asked(), 1);
    }

    #[test]
    fn login_settings_publish_typed_fields_next_to_the_extra_ones() {
        let settings: crate::LoginSettings = serde_json::from_value(serde_json::json!({
            "captcha_enabled": true, "site_name": "Admin", "site_name_i18n": {"en-US": "Admin"},
            "login_title": "Sign in"
        }))
        .unwrap();
        assert!(settings.captcha_enabled);
        assert_eq!(settings.extra.len(), 1);
        assert_eq!(
            serde_json::json!(settings),
            serde_json::json!({"captcha_enabled": true, "site_name": "Admin",
                "site_name_i18n": {"en-US": "Admin"}, "login_title": "Sign in"})
        );
        // The fields the guard reads are required, never inferred.
        assert!(
            serde_json::from_value::<crate::LoginSettings>(serde_json::json!({"site_name": "x"}))
                .is_err()
        );
    }

    #[test]
    fn a_host_credential_carries_assurance_only_for_a_verified_session_family() {
        for id in [None, Some("pat:token"), Some("session:not-a-family")] {
            assert!(
                interactive_sid(&Credential::Host {
                    credential_id: id.map(str::to_owned),
                    request_id: None,
                })
                .is_err()
            );
        }
        assert!(interactive_sid(&Credential::PersonalToken { id: "pat".into() }).is_err());
    }

    async fn whoami(
        Extension(actor): Extension<crate::Actor>,
        Extension(credential): Extension<Credential>,
    ) -> String {
        let kind = match credential {
            Credential::Host { .. } => "host",
            Credential::Cookie { .. } => "cookie",
            Credential::PersonalToken { .. } => "token",
        };
        format!("{} {kind}", actor.id)
    }

    fn table() -> Vec<Route<FakeHost>> {
        crate::routes! {
            GET "/api/v1/admin/whoami" => whoami, Query, Session, [];
            GET "/api/v1/admin/public" => crate::testing::public, Query, Anonymous, [];
            GET "/api/v1/admin/secret" => whoami, Query, Session, [NoStore];
        }
    }

    async fn call(host: FakeHost, uri: &str, context: Option<&str>) -> Response {
        let mut request = Request::get(uri).header("host", ENTRY);
        if let Some(context) = context {
            request = request.header("x-fixture-ctx", context);
        }
        crate::router(&table(), host.clone(), host)
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    async fn text(response: Response) -> String {
        String::from_utf8(
            axum::body::to_bytes(response.into_body(), 1 << 16)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn the_guard_admits_a_host_credential_and_adopts_its_request_id() {
        let host = FakeHost::new(vec![Arc::new(Accepting)]);
        let response = call(host.clone(), "/api/v1/admin/whoami", Some("staff")).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["x-request-id"], "carried-1");
        assert_eq!(text(response).await, "101 host");
        let refused = call(host, "/api/v1/admin/whoami", None).await;
        assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
        assert_ne!(refused.headers()["x-request-id"], "carried-1");
    }

    #[tokio::test]
    async fn request_correlation_is_proved_by_the_host_and_must_agree() {
        let mut host = FakeHost::new(vec![Arc::new(Accepting)]);
        host.correlation = Some(Ok("proved-1".into()));
        let response = call(host.clone(), "/api/v1/admin/public", None).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["x-request-id"], "proved-1");
        // The credential carried another id: two proofs that disagree refuse the request.
        let refused = call(host.clone(), "/api/v1/admin/whoami", Some("staff")).await;
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
        host.correlation = Some(Ok("carried-1".into()));
        let agreed = call(host.clone(), "/api/v1/admin/whoami", Some("staff")).await;
        assert_eq!(agreed.status(), StatusCode::OK);
        host.correlation = Some(Err(crate::ApiError::bad("forged correlation")));
        let forged = call(host, "/api/v1/admin/public", None).await;
        assert_eq!(forged.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn no_store_rows_are_never_cached_refusals_included() {
        let host = FakeHost::new(vec![Arc::new(Accepting)]);
        for context in [Some("staff"), None] {
            let response = call(host.clone(), "/api/v1/admin/secret", context).await;
            assert_eq!(response.headers()["cache-control"], "no-store");
            assert_eq!(response.headers()["pragma"], "no-cache");
        }
        let plain = call(host, "/api/v1/admin/whoami", Some("staff")).await;
        assert!(!plain.headers().contains_key("cache-control"));
    }
}
