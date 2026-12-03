//! The cookie-session path through `flare-admin-http`'s router over the template's real route
//! table and state, on the caller's disposable PG: sign-in, a cookie read, the CSRF double
//! submit, idempotent replays (the tenancy context's own and the crate's `Idempotent`
//! middleware) and sign-out. HTTPS Origin is handcrafted over loopback.
use super::{Check, checked, http_cases::cookies, http_cases::state, require};
use axum::extract::State;
use flare_admin::AppState;
use flare_admin_http::{ApiResult, Route, ok};
use flare_admin_kernel::api::persistence::unit_of_work::{begin, stage_response};
use serde_json::{Value, json};
use sqlx::PgPool;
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

pub async fn run(pool: &PgPool) -> Check<()> {
    let keys = checked(
        flare_admin_http::StaffKeys::from_signing_key(
            "iam-1",
            &ed25519_dalek::SigningKey::from_bytes(&[42; 32]),
        ),
        "SES signing",
    )?;
    let state = state(pool, keys)?;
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
    let outcome = scenario(&url).await;
    server.abort();
    outcome
}

async fn scenario(url: &str) -> Check<()> {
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
