use super::{Check, checked, exec, http_cases, require, snapshot};
use flare_admin_iam::api::{BoundStaffSessions, Policy};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;

pub async fn run(pool: &PgPool, keys: &flare_admin_http::StaffKeys, id: &str) -> Check<()> {
    let policy = checked(Policy::parse(&json!([id]).to_string()), "BG policy")?;
    let owner = BoundStaffSessions::new(
        pool.clone(),
        keys.signer.clone(),
        keys.projection_keys.clone(),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    )
    .with_break_glass(policy.clone());
    let initial = snapshot(pool).await?;
    require(
        owner.login(id, None, "wrong-password", "bg").await.is_err()
            && snapshot(pool).await? == initial,
        "BGP001 bad password has no session or critical event",
    )?;
    let first = checked(
        owner
            .login(id, None, "owned-bootstrap-password", "bg")
            .await,
        "BG normal login",
    )?;
    let store = flare_admin_audit::api::Store::new(
        pool.clone(),
        std::sync::Arc::new(flare_admin_kernel::api::resources::NoResources),
    );
    let forged = flare_admin_audit::api::Event::BreakGlassLogin {
        request_id: "forged-broker-request".into(),
        at_ms: super::now(pool).await?,
        scope: "platform".into(),
        actor_id: id.into(),
        session_id: uuid::Uuid::new_v4().to_string(),
        severity: "critical".into(),
    };
    require(
        store.ingest(&forged).await.is_err(),
        "BGP010 broker ingress cannot forge local IAM critical evidence",
    )?;
    let feed = checked(store.health().await, "BG durable feed")?;
    require(
        feed["critical_alerts"][0]["severity"] == "critical"
            && feed["critical_alerts"][0]["employee_id"] == id
            && feed["critical_alerts"][0]["session_id"] == first.sid,
        "BGP002 actual family and actor critical notification",
    )?;
    require(
        !feed.to_string().contains(&first.refresh)
            && !feed.to_string().contains(&first.access)
            && !feed.to_string().contains("owned-bootstrap-password"),
        "BGP003 notification excludes secrets",
    )?;
    checked(
        owner.rotate(&first.refresh, &first.csrf, None).await,
        "BG normal refresh",
    )?;
    require(
        checked(store.health().await, "BG feed")?["critical_alerts"]
            .as_array()
            .unwrap()
            .len()
            == 1,
        "BGP004 refresh does not invent a new emergency login",
    )?;
    exec(pool,"CREATE FUNCTION public.bg_fail() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.payload->>'event'='flare.audit.break_glass_login.v1' THEN RAISE EXCEPTION 'owned-audit-fault'; END IF; RETURN NEW; END $$; CREATE TRIGGER bg_fail BEFORE INSERT ON platform_audit.management_events FOR EACH ROW EXECUTE FUNCTION public.bg_fail();").await?;
    let before = snapshot(pool).await?;
    require(
        owner
            .login(id, None, "owned-bootstrap-password", "bg-fault")
            .await
            .is_err()
            && snapshot(pool).await? == before,
        "BGP005 critical audit failure rolls back family and normal audit",
    )?;
    exec(
        pool,
        "DROP TRIGGER bg_fail ON platform_audit.management_events; DROP FUNCTION public.bg_fail();",
    )
    .await?;
    // A designation is NOT a grant. Normal target model has no username bypass.
    checked(sqlx::query("UPDATE platform_iam.flare_iam_roles SET builtin_key=NULL WHERE code='platform_admin' AND scope_type='platform'").execute(pool).await,"BG own role fixture")?;
    let before = snapshot(pool).await?;
    require(
        owner
            .login(id, None, "owned-bootstrap-password", "bg-role")
            .await
            .is_err()
            && snapshot(pool).await? == before,
        "BGP006 designation without actual administrator role refused",
    )?;
    checked(
        sqlx::query("UPDATE platform_iam.flare_iam_roles SET builtin_key='platform_admin' WHERE code='platform_admin' AND scope_type='platform'")
            .execute(pool)
            .await,
        "BG restore own role fixture",
    )?;
    let (_server, url, client) = http_cases::server_with_break_glass(pool, policy).await?;
    let login = checked(
        client
            .post(format!("{url}/api/v1/admin/auth/session"))
            .header("host", "console.localhost")
            .header("origin", "https://console.localhost")
            .json(&json!({"username":"mfa_owner","password":"owned-bootstrap-password"}))
            .send()
            .await,
        "BG HTTP login",
    )?;
    require(login.status() == 200, "BGH001 normal HTTP login")?;
    let cookie = login
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|h| h.to_str().ok())
        .map(|v| v.split(';').next().unwrap().to_owned())
        .collect::<Vec<_>>()
        .join("; ");
    let response = checked(
        client
            .get(format!("{url}/api/v1/admin/audit/health"))
            .header("host", "console.localhost")
            .header("cookie", cookie)
            .send()
            .await,
        "BG health HTTP",
    )?;
    require(
        response.status() == 200,
        "BGH002 normal permission-protected alert feed",
    )?;
    let body: Value = checked(response.json().await, "BG feed JSON")?;
    require(
        body["data"]["critical_alerts"]
            .as_array()
            .is_some_and(|a| a.len() == 2),
        "BGH003 committed login alerts survive subsequent requests",
    )?;
    let anonymous = checked(
        client
            .get(format!("{url}/api/v1/admin/audit/health"))
            .header("host", "console.localhost")
            .send()
            .await,
        "BG anonymous HTTP",
    )?;
    require(
        anonymous.status() == 401,
        "BGH004 anonymous cannot read emergency identities",
    )?;
    use base64::Engine;
    let owner = owner.with_mfa_cipher(Some(Arc::new(checked(
        flare_admin_iam::api::MfaCipher::from_base64(
            &base64::engine::general_purpose::STANDARD.encode([73; 32]),
        ),
        "BG MFA cipher",
    )?)));
    let enrolled = checked(
        owner
            .begin_mfa_enrollment(
                id,
                None,
                &first.sid,
                "owned-bootstrap-password",
                flare_admin_iam::api::Authenticator::Flare,
            )
            .await,
        "BG enroll",
    )?;
    let seed = enrolled
        .uri
        .expose_once(|uri| {
            uri.split("secret=")
                .nth(1)
                .and_then(|v| v.split('&').next())
                .and_then(|v| base32::decode(base32::Alphabet::RFC4648 { padding: false }, v))
        })
        .ok_or("BG seed")?;
    let codes = checked(
        owner
            .confirm_mfa_enrollment(
                id,
                None,
                &first.sid,
                &super::otp(&seed, super::now(pool).await?),
            )
            .await,
        "BG confirm",
    )?;
    require(
        owner
            .login(id, None, "owned-bootstrap-password", "bg-bypass")
            .await
            .is_err(),
        "BGP007 designation cannot bypass enrolled MFA",
    )?;
    let before = checked(store.health().await, "BG feed")?;
    let challenge = super::challenge(&owner, id).await?;
    require(
        checked(store.health().await, "BG feed")? == before,
        "BGP008 challenge is not a successful emergency login",
    )?;
    let issued = checked(
        owner
            .complete_mfa_login(
                &challenge.challenge,
                &challenge.csrf,
                "console.localhost",
                &codes.codes[0],
            )
            .await,
        "BG MFA login",
    )?;
    let feed = checked(store.health().await, "BG final feed")?;
    require(
        feed["critical_alerts"]
            .as_array()
            .is_some_and(|a| a.len() == 3 && a.iter().any(|a| a["session_id"] == issued.sid)),
        "BGP009 completed MFA login creates one real critical alert",
    )?;
    Ok(())
}
