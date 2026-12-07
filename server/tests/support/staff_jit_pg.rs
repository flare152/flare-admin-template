//! Actual JIT UOW + normal role binding writer/publisher on a fresh owned DB.
use super::{Check, advance, checked, exec, now, otp, require};
use flare_admin_iam::api::JitElevation;
use flare_admin_iam::api::NewBinding;
use flare_admin_iam::api::RoleDefinition;

use base64::{Engine, engine::general_purpose::STANDARD};
use flare_admin_iam::api::BindingScope;
use flare_admin_iam::api::{
    Actor, BoundStaffSessions, CreateEmployee, IssuedSession, JitDecision, LoginOutcome, MfaCipher,
    Postgres, StaffManagementCommandHandler,
};
use sqlx::PgPool;
use std::{future::Future, sync::Arc};
async fn correlated<T>(actor: &Actor, work: impl Future<Output = T>) -> T {
    flare_admin_audit::api::WriteContext {
        request_id: uuid::Uuid::new_v4().to_string(),
        actor_id: actor.id.clone(),
        actor_tenant: actor.tenant_id.clone(),
        permission: None,
        reason: None,
    }
    .run(work)
    .await
}
async fn enroll(owner: &BoundStaffSessions, id: &str) -> Check<(IssuedSession, Vec<String>)> {
    let s = checked(
        owner
            .login(id, None, "owned-bootstrap-password", "jit-owned")
            .await,
        "JTP fixture login",
    )?;
    let p = checked(
        owner
            .begin_mfa_enrollment(
                id,
                None,
                &s.sid,
                "owned-bootstrap-password",
                flare_admin_iam::api::Authenticator::Flare,
            )
            .await,
        "JTP fixture enroll",
    )?;
    let seed = p
        .uri
        .expose_once(|uri| {
            uri.split("secret=")
                .nth(1)
                .and_then(|s| s.split('&').next())
                .and_then(|s| base32::decode(base32::Alphabet::RFC4648 { padding: false }, s))
        })
        .ok_or("JTP fixture seed")?;
    // Caller supplies the fixture DB's clock to avoid a separate process clock.
    // Filled by run after preparing the sessions below instead of returning OTP.
    Ok((s, vec![STANDARD.encode(seed)]))
}
fn request(role: &str) -> JitElevation {
    JitElevation {
        role_id: role.into(),
        duration_minutes: 5,
        reason: "owned local incident".into(),
    }
}
fn decision() -> JitDecision {
    JitDecision {
        approve: true,
        reason: "approved exact local scope".into(),
    }
}
pub async fn run(pool: &PgPool, keys: &flare_admin_http::StaffKeys, owner_id: &str) -> Check<()> {
    let sessions = BoundStaffSessions::new(
        pool.clone(),
        keys.signer.clone(),
        keys.projection_keys.clone(),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    )
    .with_mfa_cipher(Some(Arc::new(checked(
        MfaCipher::from_base64(&STANDARD.encode([73; 32])),
        "JTP cipher",
    )?)));
    let manager = StaffManagementCommandHandler::new(
        pool.clone(),
        keys.projection_keys.clone(),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    );
    let identity = Postgres {
        pool: pool.clone(),
        host: flare_admin::bootstrap::wire::iam::host().unwrap(),
    };
    let reviewer = checked(
        identity.authority(owner_id, None).await,
        "JTP actual reviewer",
    )?
    .actor(
        owner_id,
        &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
    );
    let staff = checked(
        manager
            .create_employee(
                &reviewer,
                &BindingScope::Platform,
                CreateEmployee {
                    username: "jit_requester".into(),
                    display_name: "JIT requester".into(),
                    password: "owned-bootstrap-password".into(),
                    avatar: None,
                    phone: None,
                    email: None,
                },
            )
            .await,
        "JTP normal employee creation",
    )?;
    let subject = staff["id"].as_str().ok_or("JTP staff id")?;
    let baseline: String = checked(
        sqlx::query_scalar(
            "SELECT id FROM platform_iam.flare_iam_roles WHERE builtin_key='platform_auditor'",
        )
        .fetch_one(pool)
        .await,
        "JTP baseline role",
    )?;
    checked(
        manager
            .change_binding(
                &reviewer,
                &BindingScope::Platform,
                subject,
                NewBinding {
                    role_id: baseline,
                    expires_at: None,
                },
                false,
            )
            .await,
        "JTP baseline binding",
    )?;
    checked(sqlx::query("UPDATE platform_iam.flare_iam_employees SET attrs=attrs-'must_change_password' WHERE id=$1").bind(subject).execute(pool).await,"JTP established fixture")?;
    let applicant = checked(
        identity.authority(subject, None).await,
        "JTP actual applicant",
    )?
    .actor(
        subject,
        &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
    );
    let custom = checked(
        manager
            .save_role(
                &reviewer,
                &BindingScope::Platform,
                None,
                RoleDefinition {
                    code: "jit_local".into(),
                    name: "Local support".into(),
                    description: None,
                },
            )
            .await,
        "JTP custom role",
    )?;
    let role = custom["id"].as_str().ok_or("JTP role id")?;
    let weak = checked(
        sessions
            .login(subject, None, "owned-bootstrap-password", "weak")
            .await,
        "JTP weak session",
    )?;
    require(
        correlated(
            &applicant,
            sessions.request_jit(&applicant, &weak.sid, request(role)),
        )
        .await
        .is_err(),
        "JTP001 unenrolled session cannot request elevation",
    )?;
    let (review_session, seed) = enroll(&sessions, owner_id).await?;
    let seed = checked(STANDARD.decode(&seed[0]), "JTP reviewer seed")?;
    let review_codes = checked(
        sessions
            .confirm_mfa_enrollment(
                owner_id,
                None,
                &review_session.sid,
                &otp(&seed, now(pool).await?),
            )
            .await,
        "JTP reviewer confirmation",
    )?;
    let (session, seed) = enroll(&sessions, subject).await?;
    let seed = checked(STANDARD.decode(&seed[0]), "JTP requester seed")?;
    let codes = checked(
        sessions
            .confirm_mfa_enrollment(subject, None, &session.sid, &otp(&seed, now(pool).await?))
            .await,
        "JTP requester confirmation",
    )?;
    http(pool, &session, &review_session, role).await?;
    let first = checked(
        correlated(
            &applicant,
            sessions.request_jit(&applicant, &session.sid, request(role)),
        )
        .await,
        "JTP first request",
    )?;
    let id = first["id"].as_str().ok_or("JTP request id")?;
    require(
        first["status"] == "pending",
        "JTP002 request has no immediate grant",
    )?;
    require(
        correlated(
            &applicant,
            sessions.request_jit(&applicant, &session.sid, request(role)),
        )
        .await
        .is_err(),
        "JTP003 duplicate pending request denied",
    )?;
    require(
        correlated(
            &applicant,
            sessions.decide_jit(
                &applicant,
                &session.sid,
                &BindingScope::Platform,
                id,
                decision(),
            ),
        )
        .await
        .is_err(),
        "JTP004 self approval denied",
    )?;
    // Normal permission edit changes the reviewed intent, not merely a display
    // name. The eventual grant must add an actual capability absent in baseline.
    checked(
        manager
            .set_permissions(
                &reviewer,
                &BindingScope::Platform,
                role,
                vec!["admin:jobs:run".into()],
            )
            .await,
        "JTP normal role edit",
    )?;
    require(
        correlated(
            &reviewer,
            sessions.decide_jit(
                &reviewer,
                &review_session.sid,
                &BindingScope::Platform,
                id,
                decision(),
            ),
        )
        .await
        .is_err(),
        "JTP005 changed role snapshot denied",
    )?;
    checked(
        correlated(
            &applicant,
            sessions.cancel_jit(&applicant, &session.sid, id),
        )
        .await,
        "JTP cancel",
    )?;
    let second = checked(
        correlated(
            &applicant,
            sessions.request_jit(&applicant, &session.sid, request(role)),
        )
        .await,
        "JTP second request",
    )?;
    let id = second["id"].as_str().ok_or("JTP second id")?;
    exec(pool,"CREATE FUNCTION public.jit_audit_fail() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.payload->>'aggregate'='staff_jit' AND NEW.payload->>'action'='approved' THEN RAISE EXCEPTION 'owned JIT audit fault'; END IF; RETURN NEW; END $$; CREATE TRIGGER jit_audit_fail BEFORE INSERT ON platform_audit.management_events FOR EACH ROW EXECUTE FUNCTION public.jit_audit_fail();").await?;
    require(
        correlated(
            &reviewer,
            sessions.decide_jit(
                &reviewer,
                &review_session.sid,
                &BindingScope::Platform,
                id,
                decision(),
            ),
        )
        .await
        .is_err(),
        "JTP006 audit tail rejects approval",
    )?;
    let absent:bool=checked(sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM platform_iam.role_bindings WHERE subject_id=$1 AND role_id=$2)").bind(subject).bind(role).fetch_one(pool).await,"JTP binding effect")?;
    require(
        absent
            && checked(
                sessions.list_jit(&applicant, &session.sid, None).await,
                "JTP rollback read",
            )?
            .iter()
            .any(|r| r["id"] == id && r["status"] == "pending"),
        "JTP007 audit rejection rolls back binding and intent",
    )?;
    exec(pool,"DROP TRIGGER jit_audit_fail ON platform_audit.management_events; DROP FUNCTION public.jit_audit_fail();").await?;
    let (a, b) = tokio::join!(
        correlated(
            &reviewer,
            sessions.decide_jit(
                &reviewer,
                &review_session.sid,
                &BindingScope::Platform,
                id,
                decision()
            )
        ),
        correlated(
            &reviewer,
            sessions.decide_jit(
                &reviewer,
                &review_session.sid,
                &BindingScope::Platform,
                id,
                decision()
            )
        )
    );
    require(
        a.is_ok() != b.is_ok(),
        "JTP008 concurrent approval commits once",
    )?;
    let approved = checked(a.or(b), "JTP approval")?;
    require(
        approved["status"] == "approved"
            && approved["binding_expires_at"].as_i64() == Some(now(pool).await? + 300000),
        "JTP009 real bounded deadline",
    )?;
    require(
        sessions
            .mfa_status(subject, None, &session.sid)
            .await
            .is_err(),
        "JTP010 grant revokes the old applicant access token",
    )?;
    let c = match checked(
        sessions
            .begin_login(
                subject,
                None,
                "owned-bootstrap-password",
                "jit-after",
                "console.localhost",
            )
            .await,
        "JTP new login",
    )? {
        LoginOutcome::Challenge(c) => c,
        _ => return Err("JTP MFA bypass"),
    };
    let issued = checked(
        sessions
            .complete_mfa_login(&c.challenge, &c.csrf, "console.localhost", &codes.codes[0])
            .await,
        "JTP new role login",
    )?;
    require(
        issued.identity.roles.iter().any(|r| r == role)
            && issued.permissions.contains("admin:jobs:run"),
        "JTP011 new login carries actual temporary role id",
    )?;
    let pending_role = checked(
        manager
            .save_role(
                &reviewer,
                &BindingScope::Platform,
                None,
                RoleDefinition {
                    code: "jit_other".into(),
                    name: "Another role".into(),
                    description: None,
                },
            )
            .await,
        "JTP pending role",
    )?;
    let pending_role = pending_role["id"].as_str().ok_or("JTP pending role id")?;
    let pending = checked(
        correlated(
            &applicant,
            sessions.request_jit(&applicant, &issued.sid, request(pending_role)),
        )
        .await,
        "JTP fresh second request",
    )?;
    let pending_id = pending["id"].as_str().ok_or("JTP pending id")?;
    advance(pool, 300001).await?;
    let current = checked(
        identity.authority(subject, None).await,
        "JTP expired authority",
    )?;
    require(
        !current.role_ids.iter().any(|r| r == role)
            && !current.permissions.contains("admin:jobs:run"),
        "JTP012 natural expiry removes authority without sweep",
    )?;
    let history = checked(
        sessions
            .list_jit(&reviewer, &review_session.sid, Some(BindingScope::Platform))
            .await,
        "JTP reviewer history",
    )?;
    require(
        history
            .iter()
            .any(|r| r["id"] == id && r["status"] == "expired"),
        "JTP013 history distinguishes expired grant",
    )?;
    require(
        correlated(
            &reviewer,
            sessions.decide_jit(
                &reviewer,
                &review_session.sid,
                &BindingScope::Platform,
                pending_id,
                decision(),
            ),
        )
        .await
        .is_err(),
        "JTP014 stale reviewer freshness cannot approve",
    )?;
    checked(
        sessions
            .verify_mfa(owner_id, None, &review_session.sid, &review_codes.codes[0])
            .await,
        "JTP reviewer step up",
    )?;
    let row:i64=checked(sqlx::query_scalar("SELECT count(*) FROM platform_audit.management_events WHERE payload->>'aggregate'='staff_jit' AND payload->>'action'='approved'").fetch_one(pool).await,"JTP audit count")?;
    require(row == 1, "JTP015 approval audit occurs once")?;
    checked(
        manager
            .reset_password(
                &reviewer,
                &BindingScope::Platform,
                subject,
                "owned-new-reset-password",
            )
            .await,
        "JTP actual reset",
    )?;
    require(
        correlated(
            &reviewer,
            sessions.decide_jit(
                &reviewer,
                &review_session.sid,
                &BindingScope::Platform,
                pending_id,
                decision(),
            ),
        )
        .await
        .is_err(),
        "JTP016 password reset invalidates the pending elevation",
    )?;
    Ok(())
}
async fn http(
    pool: &PgPool,
    applicant: &IssuedSession,
    reviewer: &IssuedSession,
    role: &str,
) -> Check<()> {
    use serde_json::{Value, json};
    let (_server, url, client) = super::http_cases::server(pool).await?;
    let request = |method: reqwest::Method, path: &str, s: &IssuedSession| {
        client
            .request(method, format!("{url}/api/v1/admin{path}"))
            .header("host", "console.localhost")
            .header("origin", "https://console.localhost")
            .header(
                "cookie",
                format!(
                    "__Host-flare_staff={}; __Host-flare_staff_csrf={}",
                    s.access, s.csrf
                ),
            )
    };
    let choices = checked(
        request(reqwest::Method::GET, "/me/jit/options", applicant)
            .send()
            .await,
        "JTH choices transport",
    )?;
    require(choices.status() == 200, "JTH001 own eligible choices HTTP")?;
    let choices: Value = checked(choices.json().await, "JTH choices body")?;
    require(
        choices["data"]
            .as_array()
            .is_some_and(|rs| rs.iter().any(|r| r["id"] == role)),
        "JTH002 choice is a real role",
    )?;
    let input = json!({"role_id":role,"duration_minutes":5,"reason":"owned HTTP review"});
    let bad = checked(
        request(reqwest::Method::POST, "/me/jit", applicant)
            .json(&input)
            .send()
            .await,
        "JTH no csrf",
    )?;
    require(bad.status() == 403, "JTH003 request requires CSRF")?;
    let submitted = checked(
        request(reqwest::Method::POST, "/me/jit", applicant)
            .header("x-csrf-token", &applicant.csrf)
            .json(&input)
            .send()
            .await,
        "JTH request",
    )?;
    require(submitted.status() == 200, "JTH004 normal request route")?;
    let submitted: Value = checked(submitted.json().await, "JTH request body")?;
    let id = submitted["data"]["id"].as_str().ok_or("JTH request id")?;
    let path = format!("/rbac/jit/{id}/decision");
    let forbidden = checked(
        request(reqwest::Method::POST, &path, applicant)
            .header("x-csrf-token", &applicant.csrf)
            .json(&json!({"approve":true,"reason":"self"}))
            .send()
            .await,
        "JTH forbidden transport",
    )?;
    require(
        forbidden.status() == 403,
        "JTH005 applicant cannot use approval permission",
    )?;
    let review = checked(
        request(reqwest::Method::GET, "/rbac/jit", reviewer)
            .send()
            .await,
        "JTH review list",
    )?;
    require(review.status() == 200, "JTH006 actual manager review route")?;
    let rejected = checked(
        request(reqwest::Method::POST, &path, reviewer)
            .header("x-csrf-token", &reviewer.csrf)
            .json(&json!({"approve":false,"reason":"owned explicit rejection"}))
            .send()
            .await,
        "JTH decision",
    )?;
    require(rejected.status() == 200, "JTH007 normal decision route")?;
    let rejected: Value = checked(rejected.json().await, "JTH decision body")?;
    require(
        rejected["data"]["status"] == "rejected"
            && rejected["data"]["binding_expires_at"].is_null(),
        "JTH008 reject has no grant",
    )?;
    Ok(())
}
