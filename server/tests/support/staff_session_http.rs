//! The cookie-session path through `flare-admin-http`'s router over the template's real route
//! table and state, on the caller's disposable PG: sign-in, a cookie read, the CSRF double
//! submit, idempotent replays (the tenancy context's own and the crate's `Idempotent`
//! middleware), a host credential source on permission and command rows (permission, audit
//! reason, audit record, cookie CSRF, session binding, sign-out) and sign-out. HTTPS Origin is
//! handcrafted over loopback.
use super::{Check, checked, http_cases::cookies, http_cases::state, require};
use axum::extract::State;
use flare_admin::AppState;
use flare_admin_http::{
    ApiError, ApiResult, Authenticated, Credential, CredentialSource, Route, ok,
};
use flare_admin_kernel::api::persistence::unit_of_work::{begin, stage_response};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

static PROBE_RUNS: AtomicUsize = AtomicUsize::new(0);

/// A command that commits its answer as an idempotency receipt, as an `Idempotent` row must.
async fn probe(State(s): State<AppState>, axum::Json(input): axum::Json<Value>) -> ApiResult {
    let run = PROBE_RUNS.fetch_add(1, Ordering::SeqCst) + 1;
    let answer = json!({"input": input, "run": run});
    let mut tx = begin(&s.pool).await?;
    stage_response(&mut tx, &answer).await?;
    tx.commit().await?;
    ok(answer)
}

fn probe_rows() -> Vec<Route<AppState>> {
    flare_admin_http::routes! {
        POST "/api/v1/admin/fixture/probe" => probe, Command, Session, [Idempotent];
    }
}

/// A host credential for tests: `x-fixture-staff: <employee id>|<tenant id or empty>|<sid or
/// empty>` names the staff member as a gateway would after verifying them.
struct FixtureSource;
#[async_trait::async_trait]
impl CredentialSource<AppState> for FixtureSource {
    async fn authenticate(
        &self,
        _host: &AppState,
        headers: &axum::http::HeaderMap,
    ) -> Option<Result<Authenticated, ApiError>> {
        let value = headers.get("x-fixture-staff")?.to_str().ok()?.to_owned();
        let mut parts = value.split('|').map(str::to_owned);
        let (id, tenant, sid) = (parts.next()?, parts.next()?, parts.next()?);
        Some(Ok(Authenticated {
            actor: flare_admin_http::Actor {
                name: format!("fixture {id}"),
                id,
                tenant_id: (!tenant.is_empty()).then_some(tenant),
                role: "staff".into(),
                must_change_password: false,
            },
            credential: Credential::Host {
                credential_id: (!sid.is_empty()).then(|| format!("session:{sid}")),
                request_id: None,
            },
        }))
    }
}

async fn scalar(pool: &PgPool, sql: &str, bind: &str, id: &'static str) -> Check<String> {
    checked(
        sqlx::query_scalar::<_, String>(sql)
            .bind(bind)
            .fetch_one(pool)
            .await,
        id,
    )
}

pub async fn run(pool: &PgPool) -> Check<()> {
    let keys = checked(
        flare_admin_http::StaffKeys::from_signing_key(
            "iam-1",
            &ed25519_dalek::SigningKey::from_bytes(&[42; 32]),
        ),
        "SES signing",
    )?;
    let mut state = state(pool, keys)?;
    state.credential_sources = vec![Arc::new(FixtureSource)];
    // The template's own router, plus one probe row mounted by the same crate router.
    let app = flare_admin::router(state.clone(), pool.clone()).merge(flare_admin_http::router(
        &probe_rows(),
        state.clone(),
        state,
    ));
    let listener = checked(
        tokio::net::TcpListener::bind("127.0.0.1:0").await,
        "SES listener",
    )?;
    let url = format!("http://{}", checked(listener.local_addr(), "SES address")?);
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let outcome = scenario(&url, pool).await;
    server.abort();
    outcome
}

async fn scenario(url: &str, pool: &PgPool) -> Check<()> {
    let client = checked(
        reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(8))
            .build(),
        "SES client",
    )?;
    let request = |method: reqwest::Method, path: &str| {
        client
            .request(method, format!("{url}/api/v1/admin{path}"))
            .header("host", "console.localhost")
            .header("origin", "https://console.localhost")
    };
    let send = |builder: reqwest::RequestBuilder, id: &'static str| async move {
        checked(builder.send().await, id)
    };
    let json = |response: reqwest::Response, id: &'static str| async move {
        require(response.status() == 200, id)?;
        checked(response.json::<Value>().await, id)
    };
    use reqwest::Method;

    // Sign-in answers with the cookies and the CSRF nonce bound into the session.
    let login = send(
        request(Method::POST, "/auth/session")
            .json(&json!({"username":"mfa_owner","password":"owned-bootstrap-password"})),
        "SES login transport",
    )
    .await?;
    let cookie = cookies(&login)?;
    let signed_in = json(login, "SES001 sign-in answers 200").await?;
    require(
        signed_in["data"]["status"] == "authenticated" && cookie.contains("__Host-flare_staff="),
        "SES002 sign-in issues the staff cookie",
    )?;
    let csrf = signed_in["data"]["csrf_token"]
        .as_str()
        .ok_or("SES csrf nonce")?
        .to_owned();

    // A read with the cookie alone.
    let permissions = json(
        send(
            request(Method::GET, "/me/permissions").header("cookie", &cookie),
            "SES permissions transport",
        )
        .await?,
        "SES003 cookie read answers 200",
    )
    .await?;
    require(
        permissions["data"]
            .as_array()
            .is_some_and(|codes| codes.iter().any(|code| code == "catalog:tenants:create")),
        "SES004 the platform owner holds tenant creation",
    )?;

    // A write needs the double-submitted CSRF nonce; tenant creation also replays its key.
    let key = uuid::Uuid::new_v4().to_string();
    let tenant = json!({"code":"session-http","name":"Session HTTP","owner":{
        "username":"session_http_owner","display_name":"Session Owner",
        "password":"Session-Owner-Passw0rd!"}});
    let create = |with_csrf: bool, body: &Value| {
        let builder = request(Method::POST, "/tenants")
            .header("cookie", &cookie)
            .header("idempotency-key", &key)
            .json(body);
        if with_csrf {
            builder.header("x-csrf-token", &csrf)
        } else {
            builder
        }
    };
    let refused = send(create(false, &tenant), "SES no-csrf transport").await?;
    require(
        refused.status() == 403,
        "SES005 a write without x-csrf-token is refused",
    )?;
    let created = json(
        send(create(true, &tenant), "SES create transport").await?,
        "SES006 the write with x-csrf-token is accepted",
    )
    .await?;
    let replayed = json(
        send(create(true, &tenant), "SES replay transport").await?,
        "SES007 the same key and body replay",
    )
    .await?;
    require(
        created["data"] == replayed["data"],
        "SES008 the replay answers the first tenant",
    )?;
    let mut other = tenant.clone();
    other["name"] = json!("Another name");
    let conflict = send(create(true, &other), "SES other body transport").await?;
    require(
        conflict.status() == 409,
        "SES009 the key with another body conflicts",
    )?;

    // The crate's Idempotent middleware: the receipt answers the retry, the handler runs once.
    let probe = |body: Value, key: &str| {
        request(Method::POST, "/fixture/probe")
            .header("cookie", &cookie)
            .header("x-csrf-token", &csrf)
            .header("idempotency-key", key)
            .json(&body)
    };
    let probe_key = uuid::Uuid::new_v4().to_string();
    let first = json(
        send(probe(json!({"n":1}), &probe_key), "SES probe transport").await?,
        "SES010 idempotent command answers 200",
    )
    .await?;
    let again = json(
        send(
            probe(json!({"n":1}), &probe_key),
            "SES probe replay transport",
        )
        .await?,
        "SES011 idempotent retry answers 200",
    )
    .await?;
    require(
        first["data"] == again["data"] && PROBE_RUNS.load(Ordering::SeqCst) == 1,
        "SES012 the retry replays the receipt without running the handler",
    )?;
    let reused = send(
        probe(json!({"n":2}), &probe_key),
        "SES probe reuse transport",
    )
    .await?;
    require(
        reused.status() == 409 && PROBE_RUNS.load(Ordering::SeqCst) == 1,
        "SES013 the key with another body conflicts",
    )?;

    // A host credential meets the same guard: permission, audit reason, audit record, CSRF of a
    // staff cookie riding along, and a session id bound to its own staff member.
    const EMPLOYEE: &str =
        "SELECT id::text FROM platform_iam.flare_iam_employees WHERE username=$1";
    let owner = scalar(pool, EMPLOYEE, "mfa_owner", "SES owner id").await?;
    let sid = scalar(
        pool,
        "SELECT sid FROM platform_iam.flare_auth_refresh_sessions WHERE user_id=$1 AND revoked_at IS NULL ORDER BY created_at DESC LIMIT 1",
        &owner,
        "SES owner sid",
    )
    .await?;
    let other = scalar(pool, EMPLOYEE, "session_http_owner", "SES tenant owner id").await?;
    let other_tenant = scalar(
        pool,
        "SELECT tenant_id::text FROM platform_iam.flare_iam_employees WHERE id=$1",
        &other,
        "SES tenant owner tenant",
    )
    .await?;
    // An established tenant owner, so only the session binding can refuse it below.
    checked(
        sqlx::query("UPDATE platform_iam.flare_iam_employees SET attrs=attrs-'must_change_password' WHERE id=$1")
            .bind(&other)
            .execute(pool)
            .await,
        "SES established tenant owner",
    )?;
    let as_host = |method: Method, path: &str, staff: String| {
        request(method, path).header("x-fixture-staff", staff)
    };
    let owner_host = format!("{owner}||");
    let owner_session = format!("{owner}||{sid}");
    let other_host = format!("{other}|{other_tenant}|");
    let other_with_owner_session = format!("{other}|{other_tenant}|{sid}");

    let denied = send(
        as_host(Method::GET, "/system/domains", other_host.clone()),
        "SES host permission transport",
    )
    .await?;
    require(
        denied.status() == 403,
        "SES017 a host credential without the permission is refused",
    )?;
    json(
        send(
            as_host(Method::GET, "/system/domains", owner_host.clone()),
            "SES host permitted transport",
        )
        .await?,
        "SES018 a host credential holding the permission passes",
    )
    .await?;
    let unreasoned = send(
        as_host(Method::DELETE, "/rbac/roles/999999", owner_host.clone()),
        "SES host reason transport",
    )
    .await?;
    require(
        unreasoned.status() == 400,
        "SES019 a host command without its audit reason is refused",
    )?;
    let request_id = unreasoned
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .ok_or("SES request id")?
        .to_owned();
    let (actor, status): (Option<String>, i32) = checked(
        sqlx::query_as("SELECT l.actor_id, c.status FROM platform_audit.flare_operation_logs l JOIN platform_audit.flare_operation_completions c USING(request_id) WHERE l.request_id=$1")
            .bind(&request_id)
            .fetch_one(pool)
            .await,
        "SES020 the host command left its audit record",
    )?;
    require(
        actor.as_deref() == Some(&*owner) && status == 400,
        "SES021 the audit names the host actor and refusal",
    )?;

    let token = json!({"name":"host-session","expires_in_days":1});
    let ambient = send(
        as_host(Method::POST, "/me/tokens", owner_session.clone())
            .header("cookie", &cookie)
            .json(&token),
        "SES host cookie no-csrf transport",
    )
    .await?;
    require(
        ambient.status() == 403,
        "SES022 a host command carrying the staff cookie needs its CSRF nonce",
    )?;
    json(
        send(
            as_host(Method::POST, "/me/tokens", owner_session.clone())
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .json(&token),
            "SES host cookie csrf transport",
        )
        .await?,
        "SES023 with the nonce the host command runs on its own session",
    )
    .await?;
    let borrowed = send(
        as_host(Method::POST, "/me/tokens", other_with_owner_session.clone()).json(&token),
        "SES borrowed session transport",
    )
    .await?;
    require(
        matches!(borrowed.status().as_u16(), 401 | 403),
        "SES024 a host cannot mint a token on another staff member's session",
    )?;
    let borrowed = send(
        as_host(Method::GET, "/me/mfa", other_with_owner_session.clone()),
        "SES borrowed mfa transport",
    )
    .await?;
    require(
        matches!(borrowed.status().as_u16(), 401 | 403),
        "SES025 a host cannot read MFA state through another staff member's session",
    )?;
    let foreign_logout = send(
        as_host(Method::POST, "/auth/logout", other_host.clone())
            .header("cookie", &cookie)
            .header("x-csrf-token", &csrf),
        "SES host logout transport",
    )
    .await?;
    require(
        foreign_logout.status() == 403,
        "SES026 a host credential ends no cookie family",
    )?;
    json(
        send(
            request(Method::GET, "/me/permissions").header("cookie", &cookie),
            "SES cookie after host logout transport",
        )
        .await?,
        "SES027 the cookie session survives a host sign-out attempt",
    )
    .await?;

    // Sign-out ends the session; the old cookie is refused.
    let logout = send(
        request(Method::POST, "/auth/logout")
            .header("cookie", &cookie)
            .header("x-csrf-token", &csrf),
        "SES logout transport",
    )
    .await?;
    let cleared = cookies(&logout)?;
    require(logout.status() == 200, "SES014 sign-out answers 200")?;
    require(
        cleared.split("; ").all(|cookie| cookie.ends_with('=')),
        "SES015 sign-out clears the cookies",
    )?;
    let after = send(
        request(Method::GET, "/me/permissions").header("cookie", &cookie),
        "SES after logout transport",
    )
    .await?;
    require(
        after.status() == 401,
        "SES016 the signed-out cookie is refused",
    )?;
    Ok(())
}
