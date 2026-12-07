//! Actual Platform router/cookies/CSRF over loopback + the caller's disposable
//! PG. HTTPS Origin is handcrafted: NOT Edge/TLS/browser or data-plane proof.
use super::{Check, checked, otp_sha1, require};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;
pub(super) struct Server(tokio::task::JoinHandle<()>);
impl Drop for Server {
    fn drop(&mut self) {
        self.0.abort();
    }
}
pub(super) fn cookies(response: &reqwest::Response) -> Check<String> {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| {
            v.to_str()
                .map(|v| v.split(';').next().unwrap().to_owned())
                .map_err(|_| "MFH cookie parse")
        })
        .collect::<Check<Vec<_>>>()
        .map(|v| v.join("; "))
}
async fn body(response: reqwest::Response) -> Check<Value> {
    if response.status() != 200 {
        return Err("MFH expected HTTP200");
    }
    require(
        response
            .headers()
            .get("cache-control")
            .is_some_and(|v| v == "no-store"),
        "MFH no-store",
    )?;
    checked(response.json::<Value>().await, "MFH JSON")
}
pub(super) async fn server(pool: &PgPool) -> Check<(Server, String, reqwest::Client)> {
    server_with_break_glass(pool, Default::default()).await
}
pub(super) async fn server_with_break_glass(
    pool: &PgPool,
    policy: flare_admin_iam::api::Policy,
) -> Check<(Server, String, reqwest::Client)> {
    let mut keys = checked(
        flare_admin_http::StaffKeys::from_signing_key(
            "iam-1",
            &ed25519_dalek::SigningKey::from_bytes(&[42; 32]),
        ),
        "MFH signing",
    )?;
    keys.mfa_cipher = Some(Arc::new(checked(
        flare_admin_iam::api::MfaCipher::from_base64(&STANDARD.encode([73; 32])),
        "MFH cipher",
    )?));
    keys.mail = Some(Arc::new(checked(
        flare_admin_iam::api::MailConfig::new(
            &STANDARD.encode([84; 32]),
            "https://console.localhost",
        ),
        "mail fixture config",
    )?));
    keys.break_glass = policy;
    let state = state(pool, keys)?;
    let listener = checked(
        tokio::net::TcpListener::bind("127.0.0.1:0").await,
        "MFH own listener",
    )?;
    let url = format!("http://{}", checked(listener.local_addr(), "MFH address")?);
    let server = Server(tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            flare_admin::router(state.clone(), state.pool.clone()),
        )
        .await;
    }));
    let client = checked(
        reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(8))
            .build(),
        "MFH client",
    )?;
    Ok((server, url, client))
}
pub(super) fn state(
    pool: &PgPool,
    keys: flare_admin_http::StaffKeys,
) -> Check<flare_admin::AppState> {
    Ok(flare_admin::AppState {
        file_bytes: Default::default(),
        pool: pool.clone(),
        trusted_proxies: Default::default(),
        deployment: flare_admin_iam::api::Deployment {
            mode: flare_admin_iam::api::AppMode::Multi,
            default_tenant_code: "unused".into(),
            entry_hosts: vec!["console.localhost".into()],
        },
        captcha: flare_admin_iam::api::Captcha::default(),
        iam: flare_admin::bootstrap::wire::iam::host().unwrap(),
        tasks: Default::default(),
        staff_keys: Arc::new(keys),
        credential_sources: Vec::new(),
    })
}
pub async fn run(pool: &PgPool) -> Check<()> {
    let (_server, url, client) = server(pool).await?;
    let request = |method: reqwest::Method, path: &str| {
        client
            .request(method, format!("{url}/api/v1/admin{path}"))
            .header("host", "console.localhost")
            .header("origin", "https://console.localhost")
    };
    const GET: reqwest::Method = reqwest::Method::GET;
    const POST: reqwest::Method = reqwest::Method::POST;
    const DELETE: reqwest::Method = reqwest::Method::DELETE;
    let login = checked(
        request(POST, "/auth/session")
            .json(&json!({"username":"mfa_owner","password":"owned-bootstrap-password"}))
            .send()
            .await,
        "MFH login transport",
    )?;
    let first_cookie = cookies(&login)?;
    let first = body(login).await?;
    require(
        first["data"]["status"] == "authenticated",
        "MFH001 normal authenticated discriminator",
    )?;
    let csrf = first["data"]["csrf_token"]
        .as_str()
        .ok_or("MFH initial csrf")?;
    let no_csrf = checked(
        request(POST, "/me/mfa/enrollment")
            .header("cookie", &first_cookie)
            .json(&json!({"current_password":"owned-bootstrap-password","authenticator":"google"}))
            .send()
            .await,
        "MFH no csrf transport",
    )?;
    require(no_csrf.status() == 403, "MFH002 enrollment requires CSRF")?;
    let unknown_app = checked(
        request(POST, "/me/mfa/enrollment")
            .header("cookie", &first_cookie)
            .header("x-csrf-token", csrf)
            .json(&json!({"current_password":"owned-bootstrap-password","authenticator":"authy"}))
            .send()
            .await,
        "MFH unknown authenticator transport",
    )?;
    require(
        unknown_app.status() == 400,
        "MFH002b enrollment refuses an unsupported authenticator",
    )?;
    let enrollment = body(checked(
        request(POST, "/me/mfa/enrollment")
            .header("cookie", &first_cookie)
            .header("x-csrf-token", csrf)
            .json(&json!({"current_password":"owned-bootstrap-password","authenticator":"google"}))
            .send()
            .await,
        "MFH enrollment transport",
    )?)
    .await?;
    let uri = enrollment["data"]["provisioning_uri"]
        .as_str()
        .ok_or("MFH URI")?;
    require(
        uri.contains("&algorithm=SHA1&digits=6&period=30"),
        "MFH002c Google Authenticator gets a SHA-1 URI",
    )?;
    let seed = uri
        .split("secret=")
        .nth(1)
        .and_then(|v| v.split('&').next())
        .and_then(|v| base32::decode(base32::Alphabet::RFC4648 { padding: false }, v))
        .ok_or("MFH seed")?;
    let confirm = body(checked(
        request(POST, "/me/mfa/confirm")
            .header("cookie", &first_cookie)
            .header("x-csrf-token", csrf)
            .json(&json!({"code":otp_sha1(&seed,super::now(pool).await?)}))
            .send()
            .await,
        "MFH confirmation transport",
    )?)
    .await?;
    let recovery = confirm["data"]["recovery_codes"]
        .as_array()
        .ok_or("MFH codes")?;
    require(recovery.len() == 8, "MFH003 normal confirmation response")?;
    let password = checked(
        request(POST, "/auth/session")
            .json(&json!({"username":"mfa_owner","password":"owned-bootstrap-password"}))
            .send()
            .await,
        "MFH MFA password transport",
    )?;
    let cleared = cookies(&password)?;
    require(
        !cleared.is_empty() && cleared.split("; ").all(|cookie| cookie.ends_with('=')),
        "MFH004 challenge issues no staff credential",
    )?;
    let challenge = body(password).await?;
    let c = &challenge["data"];
    require(
        c["status"] == "mfa_required" && c.get("roles").is_none() && c.get("me").is_none(),
        "MFH005 challenge is not a session",
    )?;
    let completion = json!({"challenge":c["challenge"],"code":recovery[0]});
    let foreign = checked(
        request(POST, "/auth/session/mfa")
            .header("origin", "https://other.localhost")
            .header(
                "x-csrf-token",
                c["csrf_token"].as_str().ok_or("MFH challenge csrf")?,
            )
            .json(&completion)
            .send()
            .await,
        "MFH foreign origin transport",
    )?;
    require(
        foreign.status() == 403,
        "MFH006 completion rejects foreign Origin",
    )?;
    let completed = checked(
        request(POST, "/auth/session/mfa")
            .header("x-csrf-token", c["csrf_token"].as_str().unwrap())
            .json(&completion)
            .send()
            .await,
        "MFH completion transport",
    )?;
    let cookie = cookies(&completed)?;
    let completed = body(completed).await?;
    require(
        completed["data"]["status"] == "authenticated" && cookie.contains("__Host-flare_staff="),
        "MFH007 both factors issue cookies",
    )?;
    let csrf = completed["data"]["csrf_token"]
        .as_str()
        .ok_or("MFH session csrf")?;
    let status = body(checked(
        request(GET, "/me/mfa")
            .header("cookie", &cookie)
            .send()
            .await,
        "MFH status transport",
    )?)
    .await?;
    require(
        status["data"]["enabled"] == true
            && status["data"]["authenticator"] == "google"
            && status["data"]["recovery_codes_remaining"] == 7
            && status["data"].get("provisioning_uri").is_none(),
        "MFH008 status is secret-free metadata",
    )?;
    let pat = body(checked(
        request(POST, "/me/tokens")
            .header("cookie", &cookie)
            .header("x-csrf-token", csrf)
            .json(&json!({"name":"mfa-http-owned","expires_in_days":1}))
            .send()
            .await,
        "MFH PAT transport",
    )?)
    .await?;
    let pat = pat["data"]["token"].as_str().ok_or("MFH PAT issued")?;
    let pat_status = checked(
        request(GET, "/me/mfa").bearer_auth(pat).send().await,
        "MFH PAT status transport",
    )?;
    require(pat_status.status() == 403, "MFH009 PAT cannot manage MFA")?;
    let replay = checked(
        request(POST, "/auth/session/mfa")
            .header("x-csrf-token", c["csrf_token"].as_str().unwrap())
            .json(&completion)
            .send()
            .await,
        "MFH replay transport",
    )?;
    require(
        replay.status() == 401,
        "MFH010 completed challenge cannot replay",
    )?;
    let disabled = body(checked(
        request(DELETE, "/me/mfa")
            .header("cookie", &cookie)
            .header("x-csrf-token", csrf)
            .json(&json!({"current_password":"owned-bootstrap-password","code":recovery[1]}))
            .send()
            .await,
        "MFH disable transport",
    )?)
    .await?;
    require(
        disabled["data"]["enabled"] == false,
        "MFH011 normal disable committed",
    )?;
    let revoked = checked(
        request(GET, "/me").bearer_auth(pat).send().await,
        "MFH revoked PAT transport",
    )?;
    require(revoked.status() == 401, "MFH012 disable revokes PAT")?;
    Ok(())
}
