//! R1 browser boundary primitives. HTTP credential authentication is separate;
//! component tests are not acceptance of the current session-route candidate.
//!
//! Callers must authenticate the session/refresh record (or login pre-session)
//! before constructing the expected CSRF value. Parsing a cookie is not authentication.
//! Neither forwarded headers nor the request URI establish the external origin.

use axum::http::{
    HeaderMap, HeaderValue, Uri,
    header::{AUTHORIZATION, COOKIE, HOST, ORIGIN, SET_COOKIE},
    uri::Authority,
};
use flare_admin_iam::api::VerifiedStaffSession;
use subtle::ConstantTimeEq;

pub const STAFF_COOKIE: &str = "__Host-flare_staff";
pub const REFRESH_COOKIE: &str = "__Host-flare_staff_refresh";
pub const CSRF_COOKIE: &str = "__Host-flare_staff_csrf";
pub const CSRF_HEADER: &str = "x-csrf-token";
const CSRF_LEN: usize = 43;
const MAX_COOKIE_HEADERS: usize = 8_192;
const MAX_ACCESS_VALUE: usize = 3_800;
const ACCESS_MAX_AGE: u32 = 900;
const REFRESH_MAX_AGE: u32 = 43_200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BrowserBoundaryError {
    #[error("invalid staff cookie")]
    InvalidCookie,
    #[error("ambiguous staff credentials")]
    AmbiguousCredentials,
    #[error("invalid authorization header")]
    InvalidAuthorization,
    #[error("invalid CSRF nonce")]
    InvalidCsrf,
    #[error("CSRF verification failed")]
    CsrfMismatch,
    #[error("invalid browser origin")]
    InvalidOrigin,
    #[error("untrusted browser origin")]
    UntrustedOrigin,
    #[error("invalid browser boundary configuration")]
    InvalidConfiguration,
}

type Result<T> = std::result::Result<T, BrowserBoundaryError>;

// No Debug implementation: credentials/nonces must not leak through diagnostics.
pub struct ExpectedSessionCsrf([u8; CSRF_LEN]);
pub struct ExpectedBootstrapCsrf([u8; CSRF_LEN]);

impl ExpectedSessionCsrf {
    /// Only the immutable output of IAM's public-key verifier can supply the
    /// expected access-session nonce. Presented cookies or raw claims are not proof.
    /// Refresh integration needs its own authenticated-record constructor.
    pub fn from_verified_session(session: &VerifiedStaffSession) -> Result<Self> {
        Ok(Self(canonical_nonce(&session.as_claims().csrf)?))
    }

    /// The nonce persisted with an authenticated refresh family, found by the presented
    /// refresh hash in `flare_auth_refresh_sessions`. The access token may already be expired
    /// on a refresh, so the verifier cannot supply the nonce there; only the refresh route
    /// may use this constructor, after the family lookup.
    pub fn from_authenticated_refresh(nonce: &str) -> Result<Self> {
        Ok(Self(canonical_nonce(nonce)?))
    }

    /// Encoding-only fixtures test this boundary, not credential authentication.
    #[cfg(test)]
    fn from_fixture_nonce(nonce: &str) -> Result<Self> {
        Ok(Self(canonical_nonce(nonce)?))
    }
}

impl ExpectedBootstrapCsrf {
    /// The input must come from a separately verified, short-lived login pre-session.
    /// Bootstrap state must not be promoted to the newly authenticated session.
    pub fn from_verified_nonce(nonce: &str) -> Result<Self> {
        Ok(Self(canonical_nonce(nonce)?))
    }
}

fn canonical_nonce(value: &str) -> Result<[u8; CSRF_LEN]> {
    let bytes = value.as_bytes();
    if bytes.len() != CSRF_LEN
        || !bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_'))
        // 32 bytes encode into 43 base64url characters; the last two bits are zero.
        || !b"AEIMQUYcgkosw048".contains(&bytes[CSRF_LEN - 1])
    {
        return Err(BrowserBoundaryError::InvalidCsrf);
    }
    let mut nonce = [0; CSRF_LEN];
    nonce.copy_from_slice(bytes);
    Ok(nonce)
}

#[derive(Default)]
pub struct StaffCookies {
    access: Option<String>,
    refresh: Option<String>,
    csrf: Option<String>,
}

impl StaffCookies {
    pub fn access(&self) -> Option<&str> {
        self.access.as_deref()
    }

    pub fn refresh(&self) -> Option<&str> {
        self.refresh.as_deref()
    }
}

pub enum StaffCredentialSource<'a> {
    Anonymous,
    Browser(&'a StaffCookies),
    /// Presentation only: the caller must verify a PAT-specific type and scope.
    PatBearer(&'a str),
}

pub struct StaffCredentials {
    cookies: StaffCookies,
    pat_bearer: Option<String>,
}

impl StaffCredentials {
    pub fn source(&self) -> StaffCredentialSource<'_> {
        if let Some(token) = &self.pat_bearer {
            StaffCredentialSource::PatBearer(token)
        } else if self.cookies.access.is_some()
            || self.cookies.refresh.is_some()
            || self.cookies.csrf.is_some()
        {
            StaffCredentialSource::Browser(&self.cookies)
        } else {
            StaffCredentialSource::Anonymous
        }
    }
}

fn cookie_value(value: &str, limit: usize) -> bool {
    !value.is_empty()
        && value.len() <= limit
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Examine every header/value; never choose the first cookie or credential as a fallback.
pub fn parse_staff_credentials(headers: &HeaderMap) -> Result<StaffCredentials> {
    let mut cookies = StaffCookies::default();
    let mut total = 0usize;
    for header in headers.get_all(COOKIE) {
        total = total.saturating_add(header.as_bytes().len());
        if total > MAX_COOKIE_HEADERS {
            return Err(BrowserBoundaryError::InvalidCookie);
        }
        let raw = header
            .to_str()
            .map_err(|_| BrowserBoundaryError::InvalidCookie)?;
        for pair in raw.split(';') {
            let (name, value) = pair
                .trim()
                .split_once('=')
                .ok_or(BrowserBoundaryError::InvalidCookie)?;
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
            {
                return Err(BrowserBoundaryError::InvalidCookie);
            }
            let slot = match name {
                STAFF_COOKIE => &mut cookies.access,
                REFRESH_COOKIE => &mut cookies.refresh,
                CSRF_COOKIE => &mut cookies.csrf,
                _ => continue,
            };
            if slot.is_some() {
                return Err(BrowserBoundaryError::AmbiguousCredentials);
            }
            if name == STAFF_COOKIE {
                if !cookie_value(value, MAX_ACCESS_VALUE) {
                    return Err(BrowserBoundaryError::InvalidCookie);
                }
            } else {
                canonical_nonce(value).map_err(|_| BrowserBoundaryError::InvalidCookie)?;
            }
            *slot = Some(value.to_owned());
        }
    }
    let mut authorization = headers.get_all(AUTHORIZATION).iter();
    let first = authorization.next();
    if authorization.next().is_some()
        || (first.is_some()
            && (cookies.access.is_some() || cookies.refresh.is_some() || cookies.csrf.is_some()))
    {
        return Err(BrowserBoundaryError::AmbiguousCredentials);
    }
    let pat_bearer = first
        .map(|value| {
            let token = value
                .to_str()
                .ok()
                .and_then(|v| v.strip_prefix("Bearer "))
                .filter(|v| cookie_value(v, MAX_ACCESS_VALUE))
                .ok_or(BrowserBoundaryError::InvalidAuthorization)?;
            Ok(token.to_owned())
        })
        .transpose()?;
    Ok(StaffCredentials {
        cookies,
        pat_bearer,
    })
}

fn authority_key(authority: &Authority) -> Result<(String, u16)> {
    let raw = authority.as_str();
    let host = authority.host();
    if raw.contains('@')
        || raw.ends_with(':')
        || host.is_empty()
        || !host.is_ascii()
        || host.ends_with('.')
        || (authority.port().is_some() && authority.port_u16().is_none())
    {
        return Err(BrowserBoundaryError::InvalidOrigin);
    }
    Ok((
        host.to_ascii_lowercase(),
        authority.port_u16().unwrap_or(443),
    ))
}

fn https_origin(value: &str) -> Result<(String, u16)> {
    if value.trim() != value || value.ends_with('/') || value.contains(['?', '#']) {
        return Err(BrowserBoundaryError::InvalidOrigin);
    }
    let uri: Uri = value
        .parse()
        .map_err(|_| BrowserBoundaryError::InvalidOrigin)?;
    let authority = uri.authority().ok_or(BrowserBoundaryError::InvalidOrigin)?;
    // Plain http only for loopback development: browsers treat localhost as a secure context,
    // so the Secure session cookies still work there and nowhere else.
    let scheme_ok = match uri.scheme_str() {
        Some("https") => true,
        Some("http") => matches!(authority.host(), "localhost" | "127.0.0.1" | "[::1]"),
        _ => false,
    };
    if !scheme_ok || uri.path_and_query().is_some_and(|p| p.as_str() != "/") {
        return Err(BrowserBoundaryError::InvalidOrigin);
    }
    authority_key(authority)
}

pub struct TrustedHttpsOrigin((String, u16));

impl TrustedHttpsOrigin {
    /// Explicit external HTTPS origin from trusted configuration, not a request header.
    pub fn parse(origin: &str) -> Result<Self> {
        https_origin(origin)
            .map(Self)
            .map_err(|_| BrowserBoundaryError::InvalidConfiguration)
    }
}

fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<&'a str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next().ok_or(BrowserBoundaryError::InvalidOrigin)?;
    if values.next().is_some() {
        return Err(BrowserBoundaryError::InvalidOrigin);
    }
    first
        .to_str()
        .map_err(|_| BrowserBoundaryError::InvalidOrigin)
}

/// Compare both Origin and Host against the configured external origin, including port.
pub fn verify_browser_origin(headers: &HeaderMap, trusted: &TrustedHttpsOrigin) -> Result<()> {
    let origin = https_origin(single_header(headers, ORIGIN.as_str())?)?;
    let host: Authority = single_header(headers, HOST.as_str())?
        .parse()
        .map_err(|_| BrowserBoundaryError::InvalidOrigin)?;
    if origin != trusted.0 || authority_key(&host)? != trusted.0 {
        return Err(BrowserBoundaryError::UntrustedOrigin);
    }
    Ok(())
}

fn verify_csrf(
    headers: &HeaderMap,
    cookies: &StaffCookies,
    expected: &[u8; CSRF_LEN],
) -> Result<()> {
    let mut values = headers.get_all(CSRF_HEADER).iter();
    let first = values.next().ok_or(BrowserBoundaryError::InvalidCsrf)?;
    if values.next().is_some() {
        return Err(BrowserBoundaryError::InvalidCsrf);
    }
    let presented = canonical_nonce(
        first
            .to_str()
            .map_err(|_| BrowserBoundaryError::InvalidCsrf)?,
    )?;
    let cookie = canonical_nonce(
        cookies
            .csrf
            .as_deref()
            .ok_or(BrowserBoundaryError::InvalidCsrf)?,
    )?;
    let matches = presented.ct_eq(&cookie) & cookie.ct_eq(expected);
    if !bool::from(matches) {
        return Err(BrowserBoundaryError::CsrfMismatch);
    }
    Ok(())
}

/// Invoke for every browser mutation, including refresh/logout. No optional expected value.
pub fn verify_session_csrf(
    headers: &HeaderMap,
    expected: &ExpectedSessionCsrf,
    trusted: &TrustedHttpsOrigin,
) -> Result<()> {
    let credentials = parse_staff_credentials(headers)?;
    if credentials.cookies.access.is_none() && credentials.cookies.refresh.is_none() {
        return Err(BrowserBoundaryError::AmbiguousCredentials);
    }
    verify_browser_origin(headers, trusted)?;
    verify_csrf(headers, &credentials.cookies, &expected.0)
}

/// Login has a distinct, already-verified pre-session nonce and cannot reuse staff cookies.
pub fn verify_login_bootstrap_csrf(
    headers: &HeaderMap,
    expected: &ExpectedBootstrapCsrf,
    trusted: &TrustedHttpsOrigin,
) -> Result<()> {
    let credentials = parse_staff_credentials(headers)?;
    if credentials.pat_bearer.is_some()
        || credentials.cookies.access.is_some()
        || credentials.cookies.refresh.is_some()
    {
        return Err(BrowserBoundaryError::AmbiguousCredentials);
    }
    verify_browser_origin(headers, trusted)?;
    verify_csrf(headers, &credentials.cookies, &expected.0)
}

/// Append three separate Set-Cookie fields; callers clamp refresh age to the absolute deadline.
/// Return the same CSRF nonce in the response body, never either authentication credential.
pub fn set_staff_cookies(
    headers: &mut HeaderMap,
    access: &str,
    refresh: &str,
    csrf: &ExpectedSessionCsrf,
    refresh_max_age: u32,
) -> Result<()> {
    set_staff_cookies_with_age(
        headers,
        access,
        refresh,
        csrf,
        ACCESS_MAX_AGE,
        refresh_max_age,
    )
}

/// Access cookie expiry follows the actual signed binding deadline, never a fixed 15 minutes.
pub fn set_staff_cookies_with_age(
    headers: &mut HeaderMap,
    access: &str,
    refresh: &str,
    csrf: &ExpectedSessionCsrf,
    access_max_age: u32,
    refresh_max_age: u32,
) -> Result<()> {
    if !cookie_value(access, MAX_ACCESS_VALUE)
        || access_max_age == 0
        || access_max_age > ACCESS_MAX_AGE
        || canonical_nonce(refresh).is_err()
        || refresh_max_age == 0
        || refresh_max_age > REFRESH_MAX_AGE
    {
        return Err(BrowserBoundaryError::InvalidCookie);
    }
    // All validation precedes mutation; the bounded ASCII values cannot inject headers.
    let nonce = std::str::from_utf8(&csrf.0).map_err(|_| BrowserBoundaryError::InvalidCsrf)?;
    for (name, value, age, http_only) in [
        (STAFF_COOKIE, access, access_max_age, "; HttpOnly"),
        (REFRESH_COOKIE, refresh, refresh_max_age, "; HttpOnly"),
        (CSRF_COOKIE, nonce, refresh_max_age, ""),
    ] {
        let cookie =
            format!("{name}={value}; Path=/; Secure{http_only}; SameSite=Strict; Max-Age={age}");
        headers.append(
            SET_COOKIE,
            HeaderValue::from_str(&cookie).map_err(|_| BrowserBoundaryError::InvalidCookie)?,
        );
    }
    Ok(())
}

pub fn clear_staff_cookies(headers: &mut HeaderMap) {
    for cookie in [
        "__Host-flare_staff=; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=0",
        "__Host-flare_staff_refresh=; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=0",
        "__Host-flare_staff_csrf=; Path=/; Secure; SameSite=Strict; Max-Age=0",
    ] {
        headers.append(SET_COOKIE, HeaderValue::from_static(cookie));
    }
}

#[cfg(test)]
mod loopback_origin_tests {
    use super::https_origin;

    #[test]
    fn plain_http_origin_is_accepted_only_on_loopback() {
        assert_eq!(
            https_origin("http://localhost:5188").unwrap(),
            ("localhost".into(), 5188)
        );
        assert!(https_origin("http://127.0.0.1:5188").is_ok());
        assert!(https_origin("http://admin.example.com").is_err());
        assert!(https_origin("http://localhost.example.com").is_err());
        assert!(https_origin("https://admin.example.com").is_ok());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONCE: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    const OTHER: &str = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBA";

    #[test]
    fn cookie_access_age_follows_role_deadline_and_validation_is_atomic() {
        let expected = ExpectedSessionCsrf::from_fixture_nonce(NONCE).unwrap();
        let mut headers = HeaderMap::new();
        set_staff_cookies_with_age(
            &mut headers,
            "jwt.payload.signature",
            OTHER,
            &expected,
            17,
            100,
        )
        .unwrap();
        let values: Vec<_> = headers
            .get_all(SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap())
            .collect();
        assert!(values[0].contains("Max-Age=17"));
        assert!(values[1].contains("Max-Age=100"));
        for age in [0, 901] {
            let mut empty = HeaderMap::new();
            assert!(
                set_staff_cookies_with_age(
                    &mut empty,
                    "jwt.payload.signature",
                    OTHER,
                    &expected,
                    age,
                    100
                )
                .is_err()
            );
            assert!(empty.is_empty());
        }
    }

    fn trusted() -> TrustedHttpsOrigin {
        TrustedHttpsOrigin::parse("https://console.example:8443").unwrap()
    }

    fn browser_headers() -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(HOST, HeaderValue::from_static("console.example:8443"));
        h.insert(
            ORIGIN,
            HeaderValue::from_static("https://console.example:8443"),
        );
        h.insert(CSRF_HEADER, HeaderValue::from_static(NONCE));
        h.insert(
            COOKIE,
            HeaderValue::from_str(&format!(
                "{STAFF_COOKIE}=jwt.payload.signature; {CSRF_COOKIE}={NONCE}"
            ))
            .unwrap(),
        );
        h
    }

    #[test]
    fn expected_nonce_comes_from_immutable_verified_session() {
        use ed25519_dalek::{
            SigningKey,
            pkcs8::{EncodePrivateKey, EncodePublicKey},
        };
        use flare_admin_iam::api::{
            StaffResources, StaffSessionIdentity, StaffSessionSigner, StaffSessionVerifier,
        };

        // CSPRNG-backed, transient test seed; no embedded or persisted private key.
        let mut seed = [0; 32];
        seed[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
        seed[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
        let key = SigningKey::from_bytes(&seed);
        let private = key.to_pkcs8_pem(Default::default()).unwrap();
        let public = key
            .verifying_key()
            .to_public_key_pem(Default::default())
            .unwrap();
        let signer = StaffSessionSigner::from_ed25519_pem("iam-1", private.as_bytes()).unwrap();
        let verifier = StaffSessionVerifier::from_ed25519_pem("iam-1", public.as_bytes()).unwrap();
        let token = signer
            .issue_at(
                StaffSessionIdentity {
                    sub: "101".into(),
                    tenant_id: Some("202".into()),
                    roles: vec!["im_admin".into()],
                    resources: StaffResources::List(vec!["303".into()]),
                    perm_v: 1,
                    must_change_password: false,
                },
                &uuid::Uuid::new_v4().to_string(),
                &uuid::Uuid::new_v4().to_string(),
                NONCE,
                1_800_000_000,
            )
            .unwrap();
        let verified = verifier.verify_at(&token, 1_800_000_000).unwrap();
        let mut raw_copy = verified.as_claims().clone();
        raw_copy.csrf = OTHER.into();
        assert_eq!(raw_copy.csrf, OTHER);
        assert_eq!(verified.as_claims().csrf, NONCE);
        let expected = ExpectedSessionCsrf::from_verified_session(&verified).unwrap();
        let mut headers = browser_headers();
        headers.insert(
            COOKIE,
            HeaderValue::from_str(&format!("{STAFF_COOKIE}={token}; {CSRF_COOKIE}={NONCE}"))
                .unwrap(),
        );
        assert!(verify_session_csrf(&headers, &expected, &trusted()).is_ok());
        headers.insert(CSRF_HEADER, HeaderValue::from_static(OTHER));
        headers.insert(
            COOKIE,
            HeaderValue::from_str(&format!("{STAFF_COOKIE}={token}; {CSRF_COOKIE}={OTHER}"))
                .unwrap(),
        );
        assert!(matches!(
            verify_session_csrf(&headers, &expected, &trusted()),
            Err(BrowserBoundaryError::CsrfMismatch)
        ));
    }

    #[test]
    fn canonical_nonce_rejects_padding_invalid_lengths_and_nonzero_tail_bits() {
        assert!(ExpectedSessionCsrf::from_fixture_nonce(NONCE).is_ok());
        for value in [
            "",
            "short",
            &format!("{NONCE}="),
            &format!("{}B", &NONCE[..42]),
        ] {
            assert!(ExpectedSessionCsrf::from_fixture_nonce(value).is_err());
        }
    }

    #[test]
    fn appends_secure_host_cookies_and_clears_with_identical_scope() {
        let mut h = HeaderMap::new();
        h.append(SET_COOKIE, HeaderValue::from_static("existing=value"));
        let expected = ExpectedSessionCsrf::from_fixture_nonce(NONCE).unwrap();
        set_staff_cookies(&mut h, "jwt.payload.signature", OTHER, &expected, 42).unwrap();
        let values: Vec<_> = h
            .get_all(SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap())
            .collect();
        assert_eq!(values.len(), 4);
        for value in &values[1..] {
            assert!(value.contains("; Path=/; Secure"));
            assert!(value.contains("; SameSite=Strict;"));
            assert!(!value.contains("Domain="));
        }
        assert!(values[1].contains("HttpOnly"));
        assert!(values[2].contains("HttpOnly"));
        assert!(!values[3].contains("HttpOnly"));
        assert!(values[1].ends_with("Max-Age=900"));
        assert!(values[2].ends_with("Max-Age=42"));
        clear_staff_cookies(&mut h);
        assert_eq!(h.get_all(SET_COOKIE).iter().count(), 7);
        assert!(
            h.get_all(SET_COOKIE)
                .iter()
                .skip(4)
                .all(|v| v.to_str().unwrap().ends_with("Max-Age=0"))
        );
    }

    #[test]
    fn cookie_serialization_rejects_injection_or_invalid_age_before_mutation() {
        for (access, refresh, age) in [
            ("bad; HttpOnly", NONCE, 1),
            ("jwt", "short", 1),
            ("jwt", NONCE, 0),
            ("jwt", NONCE, 43_201),
        ] {
            let mut h = HeaderMap::new();
            let expected = ExpectedSessionCsrf::from_fixture_nonce(NONCE).unwrap();
            assert!(set_staff_cookies(&mut h, access, refresh, &expected, age).is_err());
            assert!(!h.contains_key(SET_COOKIE));
        }
    }

    #[test]
    fn duplicate_security_cookies_are_rejected_within_and_across_headers() {
        for name in [STAFF_COOKIE, REFRESH_COOKIE, CSRF_COOKIE] {
            let value = if name == STAFF_COOKIE { "jwt" } else { NONCE };
            for separate in [false, true] {
                let mut h = HeaderMap::new();
                h.append(
                    COOKIE,
                    HeaderValue::from_str(&format!("{name}={value}")).unwrap(),
                );
                if separate {
                    h.append(
                        COOKIE,
                        HeaderValue::from_str(&format!("{name}={value}")).unwrap(),
                    );
                } else {
                    h.insert(
                        COOKIE,
                        HeaderValue::from_str(&format!("{name}={value}; {name}={value}")).unwrap(),
                    );
                }
                assert!(matches!(
                    parse_staff_credentials(&h),
                    Err(BrowserBoundaryError::AmbiguousCredentials)
                ));
            }
        }
    }

    #[test]
    fn cookie_and_authorization_never_choose_a_fallback_identity() {
        for name in [STAFF_COOKIE, REFRESH_COOKIE, CSRF_COOKIE] {
            for auth in ["Bearer pat", "Basic malformed", ""] {
                let mut h = HeaderMap::new();
                let value = if name == STAFF_COOKIE { "jwt" } else { NONCE };
                h.insert(
                    COOKIE,
                    HeaderValue::from_str(&format!("{name}={value}")).unwrap(),
                );
                h.insert(AUTHORIZATION, HeaderValue::from_str(auth).unwrap());
                assert!(matches!(
                    parse_staff_credentials(&h),
                    Err(BrowserBoundaryError::AmbiguousCredentials)
                ));
            }
        }
        let mut h = HeaderMap::new();
        h.append(AUTHORIZATION, HeaderValue::from_static("Bearer first"));
        h.append(AUTHORIZATION, HeaderValue::from_static("Bearer second"));
        assert!(matches!(
            parse_staff_credentials(&h),
            Err(BrowserBoundaryError::AmbiguousCredentials)
        ));
        h.clear();
        h.insert(AUTHORIZATION, HeaderValue::from_static("Bearer pat_token"));
        assert!(matches!(
            parse_staff_credentials(&h).unwrap().source(),
            StaffCredentialSource::PatBearer("pat_token")
        ));
    }

    #[test]
    fn csrf_requires_header_cookie_and_verified_session_binding() {
        let expected = ExpectedSessionCsrf::from_fixture_nonce(NONCE).unwrap();
        let h = browser_headers();
        assert!(verify_session_csrf(&h, &expected, &trusted()).is_ok());
        let other = ExpectedSessionCsrf::from_fixture_nonce(OTHER).unwrap();
        assert_eq!(
            verify_session_csrf(&h, &other, &trusted()),
            Err(BrowserBoundaryError::CsrfMismatch)
        );
        let mut missing = h.clone();
        missing.remove(CSRF_HEADER);
        assert!(verify_session_csrf(&missing, &expected, &trusted()).is_err());
        let mut duplicate = h.clone();
        duplicate.append(CSRF_HEADER, HeaderValue::from_static(NONCE));
        assert!(verify_session_csrf(&duplicate, &expected, &trusted()).is_err());
        let mut wrong = h.clone();
        wrong.insert(CSRF_HEADER, HeaderValue::from_static(OTHER));
        assert_eq!(
            verify_session_csrf(&wrong, &expected, &trusted()),
            Err(BrowserBoundaryError::CsrfMismatch)
        );
        let mut refresh_only = h;
        refresh_only.insert(
            COOKIE,
            HeaderValue::from_str(&format!("{REFRESH_COOKIE}={OTHER}; {CSRF_COOKIE}={NONCE}"))
                .unwrap(),
        );
        assert!(verify_session_csrf(&refresh_only, &expected, &trusted()).is_ok());
    }

    #[test]
    fn origin_and_host_are_exact_external_https_origin_not_forwarded_claims() {
        let h = browser_headers();
        assert!(verify_browser_origin(&h, &trusted()).is_ok());
        for origin in [
            "null",
            "http://console.example:8443",
            "https://console.example",
            "https://console.example:8443.evil",
            "https://console.example:8443/path",
            "https://console.example:8443/",
            "https://other.example:8443",
        ] {
            let mut bad = h.clone();
            bad.insert(ORIGIN, HeaderValue::from_str(origin).unwrap());
            bad.insert(
                "x-forwarded-host",
                HeaderValue::from_static("console.example:8443"),
            );
            bad.insert("x-forwarded-proto", HeaderValue::from_static("https"));
            assert!(verify_browser_origin(&bad, &trusted()).is_err());
        }
        let mut bad = h.clone();
        bad.insert(HOST, HeaderValue::from_static("console.example:443"));
        assert!(verify_browser_origin(&bad, &trusted()).is_err());
        for name in [HOST, ORIGIN] {
            let mut duplicate = h.clone();
            duplicate.append(name.clone(), h.get(&name).unwrap().clone());
            assert!(verify_browser_origin(&duplicate, &trusted()).is_err());
            let mut missing = h.clone();
            missing.remove(name);
            assert!(verify_browser_origin(&missing, &trusted()).is_err());
        }
    }

    #[test]
    fn https_default_port_is_equivalent_but_config_is_not_request_controlled() {
        let trusted = TrustedHttpsOrigin::parse("https://CONSOLE.example").unwrap();
        let mut h = HeaderMap::new();
        h.insert(HOST, HeaderValue::from_static("console.example:443"));
        h.insert(ORIGIN, HeaderValue::from_static("https://console.example"));
        assert!(verify_browser_origin(&h, &trusted).is_ok());
        for config in [
            "http://console.example",
            "https://console.example/",
            "https://user@console.example",
            "https://console.example/path",
            "https://console.example?query",
        ] {
            assert!(TrustedHttpsOrigin::parse(config).is_err());
        }
    }

    #[test]
    fn login_bootstrap_is_distinct_from_authenticated_session_and_pat() {
        let expected = ExpectedBootstrapCsrf::from_verified_nonce(NONCE).unwrap();
        let mut h = browser_headers();
        assert!(verify_login_bootstrap_csrf(&h, &expected, &trusted()).is_err());
        h.insert(
            COOKIE,
            HeaderValue::from_str(&format!("{CSRF_COOKIE}={NONCE}")).unwrap(),
        );
        assert!(verify_login_bootstrap_csrf(&h, &expected, &trusted()).is_ok());
        let other = ExpectedBootstrapCsrf::from_verified_nonce(OTHER).unwrap();
        assert_eq!(
            verify_login_bootstrap_csrf(&h, &other, &trusted()),
            Err(BrowserBoundaryError::CsrfMismatch)
        );
        h.insert(AUTHORIZATION, HeaderValue::from_static("Bearer pat"));
        assert!(verify_login_bootstrap_csrf(&h, &expected, &trusted()).is_err());
    }
}
