//! Staff cookie sessions on Control's own Management surface (v4 R1-1).
//!
//! The access token is an EdDSA JWT from `flare_admin_iam::api`, carried in the
//! `__Host-flare_staff` cookie next to a refresh nonce and a CSRF nonce (`crate::iam::browser`).
//! This module owns what sits between those primitives and HTTP: key material, the identity
//! projected into claims, the session routes, personal access tokens for CLI/CI, and the
//! credential resolution shared by the guard and the RBAC caller extractor. A Bearer that is
//! not a personal token is refused: there is no other staff login.
use crate::{
    error::{ApiError, ApiResult, ok},
    guard::access::Actor,
    guard::client_ip::ClientIp,
    host::AdminHost,
    iam::auth,
    iam::browser::{
        self, ExpectedSessionCsrf, StaffCookies, StaffCredentialSource, TrustedHttpsOrigin,
    },
};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode, header::HOST, uri::Authority},
    response::{IntoResponse, Response},
};
use ed25519_dalek::{SigningKey, pkcs8::EncodePrivateKey};
use flare_admin_iam::api::IamKeys;
use flare_admin_iam::api::{
    BoundStaffSessions, IssuedSession, Login, Postgres, RefreshLifetime, StaffSessionStore,
    fingerprint, staff_sessions as sessions, staff_sessions::PAT_DEFAULT_TTL_DAYS,
    staff_sessions::PAT_MAX_TTL_DAYS, staff_sessions::PAT_NAME_MAX,
    staff_sessions::StaffSessionQueries,
};
use flare_admin_iam::api::{StaffSessionSigner, StaffSessionVerifier, VerifiedStaffSession};

use serde_json::{Value, json};
use std::sync::Arc;

/// Signing and verification halves of the host's IAM key. A gateway only ever receives the
/// public half, through the role bundle JWKS.
pub struct StaffKeys {
    pub kid: String,
    pub signer: Arc<StaffSessionSigner>,
    pub projection_keys: IamKeys,
    pub verifier: StaffSessionVerifier,
    pub mfa_cipher: Option<Arc<flare_admin_iam::api::MfaCipher>>,
    pub mail: Option<Arc<flare_admin_iam::api::MailConfig>>,
    pub break_glass: flare_admin_iam::api::Policy,
}
impl StaffKeys {
    pub fn from_signing_key(kid: &str, key: &SigningKey) -> anyhow::Result<Self> {
        Self::from_keyset(kid, key, None)
    }
    pub fn from_keyset(
        kid: &str,
        key: &SigningKey,
        public_jwks: Option<&str>,
    ) -> anyhow::Result<Self> {
        let private = key
            .to_pkcs8_pem(Default::default())
            .map_err(|_| anyhow::anyhow!("IAM signing key cannot be encoded"))?;
        let signer = StaffSessionSigner::from_ed25519_pem(kid, private.as_bytes())
            .map_err(|e| anyhow::anyhow!("IAM signing key: {e}"))?;
        let active = IamKeys::ed25519(kid, &key.verifying_key().to_bytes());
        let jwks = match public_jwks {
            Some(raw) if raw.len() <= 16384 => serde_json::from_str(raw)
                .map_err(|_| anyhow::anyhow!("invalid IAM public key ring (JWKS)"))?,
            Some(_) => anyhow::bail!("IAM public key ring (JWKS) exceeds limit"),
            None => active.jwks.clone(),
        };
        let verifier = StaffSessionVerifier::from_jwks(&jwks)
            .map_err(|e| anyhow::anyhow!("IAM public key: {e}"))?;
        anyhow::ensure!(
            jwks["keys"].as_array().is_some_and(|keys| keys
                .iter()
                .any(|entry| entry["kid"] == kid && entry["x"] == active.jwks["keys"][0]["x"])),
            "IAM public key ring must contain the active signing key"
        );
        Ok(Self {
            kid: kid.to_owned(),
            signer: Arc::new(signer),
            projection_keys: IamKeys { jwks },
            verifier,
            mfa_cipher: None,
            mail: None,
            break_glass: Default::default(),
        })
    }
}

/// What authenticated the request. The guard enforces CSRF only for cookie sessions and
/// handlers refuse token escalation (a personal token cannot mint another one).
#[derive(Clone)]
pub enum Credential {
    Cookie {
        session: Box<VerifiedStaffSession>,
    },
    PersonalToken {
        id: String,
    },
    /// Proved by a host [`crate::CredentialSource`] (a gateway that already verified the staff
    /// session or token and its CSRF, say). `credential_id` names the staff credential it saw
    /// (`session:<family>` or `pat:<id>`); `request_id` is a correlation id it verified.
    Host {
        credential_id: Option<String>,
        request_id: Option<String>,
    },
}
#[derive(Clone)]
pub struct Authenticated {
    pub actor: Actor,
    pub credential: Credential,
}

fn now_ms() -> i64 {
    flare_admin_kernel::api::time_ms::unix_millis_now()
}
fn seconds(ms: i64) -> u64 {
    u64::try_from(ms / 1000).unwrap_or(0)
}
pub fn store<S: AdminHost>(s: &S) -> Postgres {
    Postgres {
        pool: s.pool().clone(),
        host: s.iam_host().clone(),
    }
}
pub fn bound_store<S: AdminHost>(s: &S) -> BoundStaffSessions {
    BoundStaffSessions::new(
        s.pool().clone(),
        s.staff_keys().signer.clone(),
        s.staff_keys().projection_keys.clone(),
        Arc::new(flare_admin_iam::api::RoleChangeOutbox),
        s.iam_host().clone(),
    )
    .with_mfa_cipher(s.staff_keys().mfa_cipher.clone())
    .with_break_glass(s.staff_keys().break_glass.clone())
}
fn csrf_denied() -> ApiError {
    ApiError::new(StatusCode::FORBIDDEN, "跨站请求校验失败")
}
fn unavailable() -> ApiError {
    ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "会话签发失败")
}

/// IAM's staff-session rules over this process's stores.
fn queries<S: AdminHost>(s: &S) -> (Postgres, Postgres) {
    (store(s), store(s))
}
/// Resolve the request's credentials without any realm check (the guard adds it): the host's
/// credential sources first, then the staff cookie or a personal token.
pub async fn authenticate<S: AdminHost>(s: &S, h: &HeaderMap) -> Result<Authenticated, ApiError> {
    for source in s.credential_sources() {
        if let Some(authenticated) = source.authenticate(s, h).await {
            return authenticated;
        }
    }
    let credentials = browser::parse_staff_credentials(h).map_err(|_| ApiError::unauthorized())?;
    match credentials.source() {
        StaffCredentialSource::Anonymous => Err(ApiError::unauthorized()),
        StaffCredentialSource::Browser(cookies) => {
            let (actor, session) = cookie_session(s, cookies).await?;
            Ok(Authenticated {
                actor,
                credential: Credential::Cookie {
                    session: Box::new(session),
                },
            })
        }
        StaffCredentialSource::PatBearer(token) => {
            let (sessions, authority) = queries(s);
            let (actor, id) = StaffSessionQueries {
                sessions: &sessions,
                authority: &authority,
            }
            .personal_token(token, now_ms())
            .await?;
            Ok(Authenticated {
                actor,
                credential: Credential::PersonalToken { id },
            })
        }
    }
}

async fn cookie_session<S: AdminHost>(
    s: &S,
    cookies: &StaffCookies,
) -> Result<(Actor, VerifiedStaffSession), ApiError> {
    let token = cookies.access().ok_or_else(ApiError::unauthorized)?;
    let (sessions, authority) = queries(s);
    Ok(StaffSessionQueries {
        sessions: &sessions,
        authority: &authority,
    }
    .cookie_session(&s.staff_keys().verifier, token, seconds(now_ms()))
    .await?)
}

/// The browser's external origin is `https://` plus the request authority. The hostname is only
/// accepted after the realm and entry-host checks every Management request already passes; here
/// it anchors the Origin comparison, which is what defeats a cross-site request. Edge forwards
/// the client's `Host` unchanged (`$http_host`), including a non-default port.
fn trusted_origin(h: &HeaderMap) -> Result<TrustedHttpsOrigin, ApiError> {
    let authority: Authority = h
        .get(HOST)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(csrf_denied)?
        .parse()
        .map_err(|_| csrf_denied())?;
    TrustedHttpsOrigin::parse(&format!("https://{authority}")).map_err(|_| csrf_denied())
}
pub(crate) fn require_login_origin(headers: &HeaderMap) -> Result<(), ApiError> {
    browser::verify_browser_origin(headers, &trusted_origin(headers)?).map_err(|_| csrf_denied())
}

/// Every browser mutation: Origin and Host must name the same external origin and the CSRF
/// header must equal both the CSRF cookie and the nonce bound into the verified session.
pub fn require_csrf(h: &HeaderMap, session: &VerifiedStaffSession) -> Result<(), ApiError> {
    let expected = ExpectedSessionCsrf::from_verified_session(session)
        .map_err(|_| ApiError::unauthorized())?;
    browser::verify_session_csrf(h, &expected, &trusted_origin(h)?).map_err(|_| csrf_denied())
}

/// A mutation authenticated otherwise (a host credential) that still carries the staff cookie
/// must pass that cookie's CSRF check: the browser sends the cookie on any cross-site request,
/// so its presence alone never vouches for the request. A cookie that does not verify refuses.
pub async fn require_cookie_csrf<S: AdminHost>(s: &S, h: &HeaderMap) -> Result<(), ApiError> {
    let credentials = browser::parse_staff_credentials(h).map_err(|_| ApiError::unauthorized())?;
    let StaffCredentialSource::Browser(cookies) = credentials.source() else {
        return Ok(());
    };
    let (_, session) = cookie_session(s, cookies).await?;
    require_csrf(h, &session)
}

pub fn mutates(method: &Method) -> bool {
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

pub async fn permissions<S: AdminHost>(s: &S, a: &Actor) -> Result<Vec<String>, ApiError> {
    let (sessions, authority) = queries(s);
    Ok(StaffSessionQueries {
        sessions: &sessions,
        authority: &authority,
    }
    .permissions(a)
    .await?)
}

fn refresh_max_age(lifetime: &RefreshLifetime, now: i64) -> u32 {
    u32::try_from(((lifetime.expires_at_ms() - now) / 1000).clamp(1, 43_200)).unwrap_or(1)
}
fn access_seconds(issued: &IssuedSession, now: i64) -> u64 {
    seconds(issued.access_expires_at_ms).saturating_sub(seconds(now))
}

/// The cookies are only ever set from a token this process has just signed and verified.
fn session_response(
    keys: &StaffKeys,
    body: Value,
    access: &str,
    refresh: &str,
    now_secs: u64,
    max_age: u32,
    actor: Actor,
) -> Result<Response, ApiError> {
    let verified = keys
        .verifier
        .verify_at(access, now_secs)
        .map_err(|_| unavailable())?;
    let expected =
        ExpectedSessionCsrf::from_verified_session(&verified).map_err(|_| unavailable())?;
    let mut response = ok(body)?.into_response();
    let access_age = u32::try_from(verified.as_claims().exp.saturating_sub(now_secs))
        .map_err(|_| unavailable())?;
    browser::set_staff_cookies_with_age(
        response.headers_mut(),
        access,
        refresh,
        &expected,
        access_age,
        max_age,
    )
    .map_err(|_| unavailable())?;
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    response.extensions_mut().insert(actor);
    Ok(response)
}

/// `POST /api/v1/admin/auth/session`: password login that answers with cookies. A stale staff
/// cookie on the request is simply replaced; cross-site submissions are refused by Origin.
pub async fn session_login<S: AdminHost>(
    State(s): State<S>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Json(b): Json<Login>,
) -> Result<Response, ApiError> {
    browser::verify_browser_origin(&headers, &trusted_origin(&headers)?)
        .map_err(|_| csrf_denied())?;
    let (policy, _) = auth::login_policy(&s, &headers).await?;
    let password = b.password.clone();
    let (attempt_key, actor) = auth::commands(&s)
        .verify_credentials(b, policy, &ip)
        .await?;
    let outcome = bound_store(&s)
        .begin_login(
            &actor.id,
            actor.tenant_id.as_deref(),
            &password,
            &attempt_key,
            &auth::host(&headers)?,
        )
        .await?;
    let issued = match outcome {
        flare_admin_iam::api::LoginOutcome::Session(issued) => *issued,
        flare_admin_iam::api::LoginOutcome::Challenge(challenge) => {
            let mut response=ok(json!({"status":"mfa_required","challenge":challenge.challenge,"csrf_token":challenge.csrf,
                "expires_in":((challenge.expires_at-now_ms())/1000).max(0)}))?.into_response();
            browser::clear_staff_cookies(response.headers_mut());
            response
                .headers_mut()
                .insert("cache-control", "no-store".parse().unwrap());
            return Ok(response);
        }
    };
    issued_login_response(&s, issued, actor).await
}
pub(crate) async fn issued_login_response<S: AdminHost>(
    s: &S,
    issued: IssuedSession,
    actor: Actor,
) -> Result<Response, ApiError> {
    let keys = s.staff_keys();
    let now = now_ms();
    let max_age = refresh_max_age(&issued.refresh_lifetime, now);
    let body = json!({
        "status": "authenticated",
        "csrf_token": issued.csrf,
        "expires_in": access_seconds(&issued, now),
        "refresh_expires_in": max_age,
        "me": auth::profile_payload(s, &actor).await?,
        "permissions": issued.permissions,
        "scope": {"tenant_id": issued.identity.tenant_id, "resources": issued.identity.resources},
        "roles": issued.identity.roles,
    });
    session_response(
        keys,
        body,
        &issued.access,
        &issued.refresh,
        seconds(now),
        max_age,
        actor,
    )
}

/// `POST /api/v1/admin/auth/session/refresh`: rotate the refresh family and issue a new access
/// token. Authentication is the refresh cookie plus the CSRF nonce bound to that family; the
/// access cookie may already be expired. An ended family answers 401 and clears the cookies.
pub async fn session_refresh<S: AdminHost>(
    State(s): State<S>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let keys = s.staff_keys();
    let credentials =
        browser::parse_staff_credentials(&headers).map_err(|_| ApiError::unauthorized())?;
    let StaffCredentialSource::Browser(cookies) = credentials.source() else {
        return Err(ApiError::unauthorized());
    };
    let presented = cookies.refresh().ok_or_else(ApiError::unauthorized)?;
    let presented_hash = fingerprint(presented);
    let Some(record) = store(&s).find_refresh(&presented_hash).await? else {
        return Ok(cleared(ApiError::unauthorized()));
    };
    let expected = ExpectedSessionCsrf::from_authenticated_refresh(&record.csrf_nonce)
        .map_err(|_| ApiError::unauthorized())?;
    browser::verify_session_csrf(&headers, &expected, &trusted_origin(&headers)?)
        .map_err(|_| csrf_denied())?;
    let issued = match bound_store(&s)
        .rotate(
            presented,
            &record.csrf_nonce,
            record.actor.tenant_id.as_deref(),
        )
        .await
    {
        Ok(issued) => issued,
        Err(flare_admin_kernel::api::Error::Unauthorized) => {
            return Ok(cleared(ApiError::unauthorized()));
        }
        Err(error) => return Err(error.into()),
    };
    let now = now_ms();
    let max_age = refresh_max_age(&issued.refresh_lifetime, now);
    let body = json!({
        "csrf_token": issued.csrf,
        "expires_in": access_seconds(&issued, now),
        "refresh_expires_in": max_age,
        "roles": issued.identity.roles,
        "permissions": issued.permissions,
        "scope": {"tenant_id": issued.identity.tenant_id, "resources": issued.identity.resources},
    });
    session_response(
        keys,
        body,
        &issued.access,
        &issued.refresh,
        seconds(now),
        max_age,
        record.actor,
    )
}

fn cleared(error: ApiError) -> Response {
    let mut response = error.into_response();
    browser::clear_staff_cookies(response.headers_mut());
    response
}

/// `POST /api/v1/admin/auth/logout` for the cookie session that authenticated the request: end
/// the family, revoke the access token and clear the cookies. The guard has already verified
/// the session and its CSRF nonce.
pub async fn logout_session<S: AdminHost>(
    s: &S,
    session: &VerifiedStaffSession,
) -> Result<Response, ApiError> {
    bound_store(s)
        .logout(&session.as_claims().sub, &session.as_claims().sid)
        .await?;
    let mut response = ok(json!("ok"))?.into_response();
    browser::clear_staff_cookies(response.headers_mut());
    Ok(response)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPersonalToken {
    pub name: String,
    pub expires_in_days: Option<i64>,
}

pub async fn tokens_list<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
) -> ApiResult {
    let tokens = store(&s).list_personal_tokens(&a.id).await?;
    let tokens: Vec<_> = tokens
        .iter()
        .map(|t| {
            json!({
                "id": t.id,
                "name": t.name,
                "created_at": t.created_at,
                "expires_at": t.expires_at,
                "last_used_at": t.last_used_at,
                "revoked_at": t.revoked_at,
            })
        })
        .collect();
    ok(json!(tokens))
}

/// The token is returned exactly once. Only an interactive session may mint one: a personal
/// token cannot create further tokens.
pub async fn tokens_create<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Extension(credential): Extension<Credential>,
    Json(b): Json<NewPersonalToken>,
) -> Result<Response, ApiError> {
    let sid = interactive_sid(&credential)?;
    let name = b.name.trim();
    crate::error::required(name, "令牌名称", PAT_NAME_MAX)?;
    let days = b.expires_in_days.unwrap_or(PAT_DEFAULT_TTL_DAYS);
    if !(1..=PAT_MAX_TTL_DAYS).contains(&days) {
        return Err(ApiError::bad(format!("有效期须为 1–{PAT_MAX_TTL_DAYS} 天")));
    }
    let token = sessions::new_personal_token();
    let now = now_ms();
    let record = store(&s)
        .issue_personal_token_for_session(
            &a,
            name,
            &fingerprint(&token),
            now + days * 86_400_000,
            Some(&sid),
        )
        .await?;
    let mut response = ok(json!({
        "token": token,
        "id": record.id,
        "name": record.name,
        "created_at": record.created_at,
        "expires_at": record.expires_at,
    }))?
    .into_response();
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    Ok(response)
}

/// Only a verified cookie session, or a host credential naming the session family it verified,
/// can carry interactive assurance.
pub fn interactive_sid(credential: &Credential) -> Result<String, ApiError> {
    let sid = match credential {
        Credential::Cookie { session } => session.as_claims().sid.clone(),
        Credential::Host {
            credential_id: Some(id),
            ..
        } => id
            .strip_prefix("session:")
            .ok_or_else(ApiError::forbidden)?
            .to_owned(),
        _ => return Err(ApiError::forbidden()),
    };
    if uuid::Uuid::parse_str(&sid).is_err() {
        return Err(ApiError::unauthorized());
    }
    Ok(sid)
}

pub async fn tokens_revoke<S: AdminHost>(
    State(s): State<S>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    if !store(&s)
        .revoke_personal_token(&a.id, &id, now_ms())
        .await?
    {
        return Err(ApiError::missing());
    }
    ok(json!("ok"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_signer_and_projected_public_ring_are_the_same_authority() {
        let old = SigningKey::from_bytes(&[71; 32]);
        let new = SigningKey::from_bytes(&[72; 32]);
        let a = IamKeys::ed25519("iam-1", &old.verifying_key().to_bytes());
        let b = IamKeys::ed25519("iam-2", &new.verifying_key().to_bytes());
        let ring = serde_json::json!({"keys":[a.jwks["keys"][0],b.jwks["keys"][0]]});
        let keys = StaffKeys::from_keyset("iam-2", &new, Some(&ring.to_string())).unwrap();
        assert_eq!(keys.kid, "iam-2");
        assert_eq!(keys.projection_keys.jwks, ring);
        assert!(StaffKeys::from_keyset("iam-2", &new, Some(&a.jwks.to_string())).is_err());
        assert!(StaffKeys::from_keyset("iam-2", &old, Some(&ring.to_string())).is_err());
        assert!(StaffKeys::from_keyset("iam-2", &new, Some("")).is_err());
    }
    use axum::http::HeaderValue;

    #[test]
    fn trusted_origin_is_https_host_with_port() {
        let mut h = HeaderMap::new();
        h.insert(HOST, HeaderValue::from_static("console.example:8443"));
        h.insert(
            axum::http::header::ORIGIN,
            HeaderValue::from_static("https://console.example:8443"),
        );
        let trusted = trusted_origin(&h).unwrap();
        assert!(browser::verify_browser_origin(&h, &trusted).is_ok());
        h.insert(
            axum::http::header::ORIGIN,
            HeaderValue::from_static("https://console.example"),
        );
        assert!(browser::verify_browser_origin(&h, &trusted).is_err());
        h.remove(HOST);
        assert_eq!(
            trusted_origin(&h).map(|_| ()).unwrap_err().status,
            StatusCode::FORBIDDEN
        );
    }

    #[test]
    fn refresh_max_age_tracks_remaining_idle_lifetime() {
        let now = 1_800_000_000_000;
        let lifetime = RefreshLifetime::start(now).unwrap();
        assert_eq!(refresh_max_age(&lifetime, now), 43_200);
        assert_eq!(refresh_max_age(&lifetime, now + 43_199_000), 1);
        assert_eq!(refresh_max_age(&lifetime, now + 60_000), 43_140);
    }

    #[test]
    fn only_reads_skip_csrf() {
        assert!(!mutates(&Method::GET));
        assert!(!mutates(&Method::HEAD));
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            assert!(mutates(&method));
        }
    }
}
