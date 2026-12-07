//! Actual IAM/PG and SMTP socket, only on the parent nonce-owned database.
use super::{Check, advance, checked, exec, now, otp, require};
use flare_admin_iam::api::NewBinding;

use base64::{Engine, engine::general_purpose::STANDARD};
use flare_admin_iam::api::{
    Actor, BindingScope, BoundStaffSessions, CreateEmployee, LoginOutcome, LoginPolicy, MailConfig,
    MfaCipher, Postgres, SmtpDelivery, StaffMail, StaffManagementCommandHandler,
};
use sqlx::{PgPool, Row};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
const HOST: &str = "console.localhost";
struct ReceiverTask(tokio::task::JoinHandle<Check<String>>);
impl Drop for ReceiverTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}
fn policy() -> LoginPolicy {
    LoginPolicy {
        tenant_id: None,
        tenant_code: None,
        allow_platform: true,
        captcha_enabled: false,
    }
}
async fn smtp(mail: &StaffMail) -> Check<String> {
    let listener = checked(
        tokio::net::TcpListener::bind("127.0.0.1:0").await,
        "mail own SMTP listener",
    )?;
    let address = checked(listener.local_addr(), "mail SMTP address")?;
    let mut receiver = ReceiverTask(tokio::spawn(async move {
        let mut accepted = String::new();
        for _ in 0..1 {
            let (socket, _) = listener.accept().await.map_err(|_| "mail SMTP accept")?;
            let (read, mut write) = socket.into_split();
            let mut read = BufReader::new(read);
            write
                .write_all(b"220 localhost ESMTP\r\n")
                .await
                .map_err(|_| "mail SMTP greeting")?;
            let mut data = false;
            for _ in 0..256 {
                let mut line = String::new();
                if read
                    .read_line(&mut line)
                    .await
                    .map_err(|_| "mail SMTP read")?
                    == 0
                {
                    break;
                }
                if line.len() > 16384 || accepted.len() > 65536 {
                    return Err("mail SMTP bounded data");
                }
                let reply = if data {
                    if line == ".\r\n" {
                        data = false;
                        b"250 accepted\r\n".as_slice()
                    } else {
                        accepted.push_str(&line);
                        continue;
                    }
                } else if line.starts_with("EHLO") {
                    b"250-localhost\r\n250 8BITMIME\r\n".as_slice()
                } else if line.starts_with("DATA") {
                    data = true;
                    b"354 send data\r\n".as_slice()
                } else if line.starts_with("QUIT") {
                    write
                        .write_all(b"221 bye\r\n")
                        .await
                        .map_err(|_| "mail SMTP quit")?;
                    break;
                } else {
                    b"250 ok\r\n".as_slice()
                };
                write
                    .write_all(reply)
                    .await
                    .map_err(|_| "mail SMTP write")?;
            }
        }
        Ok::<_, &'static str>(accepted)
    }));
    let delivery = checked(
        SmtpDelivery::controlled_loopback(address, "noreply@flare.localhost"),
        "mail local transport",
    )?;
    checked(mail.deliver_one(&delivery).await, "mail first delivery")?;
    let bytes = checked(
        checked(
            tokio::time::timeout(std::time::Duration::from_secs(4), &mut receiver.0).await,
            "mail SMTP timeout",
        )?,
        "mail SMTP task",
    )??;
    let decoded = bytes.replace("=\r\n", "").replace("=3D", "=");
    let token = decoded
        .split("#token=")
        .nth(1)
        .and_then(|s| s.split(|c: char| c.is_whitespace()).next())
        .ok_or("mail SMTP token")?
        .to_owned();
    require(token.len() == 54, "mail actual token length")?;
    Ok(token)
}
async fn actor(pool: &PgPool, id: &str) -> Check<Actor> {
    Ok(checked(
        Postgres {
            pool: pool.clone(),
            host: flare_admin::bootstrap::wire::iam::host().unwrap(),
        }
        .authority(id, None)
        .await,
        "mail actor",
    )?
    .actor(
        id,
        &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
    ))
}
async fn token_count(pool: &PgPool) -> Check<i64> {
    checked(
        sqlx::query_scalar("SELECT count(*) FROM platform_iam.staff_mail_tokens")
            .fetch_one(pool)
            .await,
        "mail token count",
    )
}
pub async fn run(pool: &PgPool, keys: &flare_admin_http::StaffKeys, id: &str) -> Check<()> {
    // HTTP JWT verification uses the process clock: run before advancing the
    // disposable DB's deterministic clock for quota and expiry scenarios.
    http(pool).await?;
    let config = Arc::new(checked(
        MailConfig::new(&STANDARD.encode([84; 32]), "https://console.localhost"),
        "mail config",
    )?);
    let mail = StaffMail::new(
        pool.clone(),
        keys.projection_keys.clone(),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
        config,
    );
    let sessions = BoundStaffSessions::new(
        pool.clone(),
        keys.signer.clone(),
        keys.projection_keys.clone(),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    )
    .with_mfa_cipher(Some(Arc::new(checked(
        MfaCipher::from_base64(&STANDARD.encode([73; 32])),
        "mail MFA config",
    )?)));
    let manager = StaffManagementCommandHandler::new(
        pool.clone(),
        keys.projection_keys.clone(),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    );
    let admin = actor(pool, id).await?;
    let session = checked(
        sessions
            .login(id, None, "owned-bootstrap-password", "mail-reviewer")
            .await,
        "mail manager session",
    )?;
    let target = checked(
        manager
            .create_employee(
                &admin,
                &BindingScope::Platform,
                CreateEmployee {
                    username: "mail_invitee".into(),
                    display_name: "Mail invitee".into(),
                    password: "owned-bootstrap-password".into(),
                    avatar: None,
                    phone: None,
                    email: Some("invitee@flare.localhost".into()),
                },
            )
            .await,
        "mail create normal employee",
    )?;
    let target = target["id"].as_str().ok_or("mail target id")?;
    let role: String = checked(
        sqlx::query_scalar(
            "SELECT id FROM platform_iam.flare_iam_roles WHERE builtin_key='platform_auditor'",
        )
        .fetch_one(pool)
        .await,
        "mail role",
    )?;
    checked(
        manager
            .change_binding(
                &admin,
                &BindingScope::Platform,
                target,
                NewBinding {
                    role_id: role.clone(),
                    expires_at: None,
                },
                false,
            )
            .await,
        "mail normal binding",
    )?;
    // Binding changed only target access JTIs, not the manager's family.
    checked(
        mail.invite(
            &admin,
            &session.sid,
            &BindingScope::Platform,
            target,
            &policy(),
            HOST,
        )
        .await,
        "mail normal invitation",
    )?;
    let row=checked(sqlx::query("SELECT t.token_hash,o.payload FROM platform_iam.staff_mail_tokens t JOIN platform_iam.staff_mail_outbox o USING(id) WHERE t.subject_id=$1").bind(target).fetch_one(pool).await,"mail encrypted row")?;
    require(
        row.get::<String, _>("token_hash").len() == 64
            && !String::from_utf8_lossy(&row.get::<Vec<u8>, _>("payload")).contains("staff_mail_"),
        "MLP001 hash and encrypted durable intent",
    )?;
    // A real refused connection persists a bounded retry without inventing delivery.
    let unavailable = checked(
        tokio::net::TcpListener::bind("127.0.0.1:0").await,
        "mail refused socket",
    )?;
    let address = checked(unavailable.local_addr(), "mail refused address")?;
    drop(unavailable);
    checked(
        mail.deliver_one(&checked(
            SmtpDelivery::controlled_loopback(address, "noreply@flare.localhost"),
            "mail refused transport",
        )?)
        .await,
        "mail failed attempt",
    )?;
    let status:(String,i16,bool)=checked(sqlx::query_as("SELECT status,attempts,payload IS NOT NULL FROM platform_iam.staff_mail_outbox WHERE subject_id=$1").bind(target).fetch_one(pool).await,"mail retry row")?;
    require(
        status == ("pending".into(), 1, true),
        "MLP002 SMTP failure persisted without success",
    )?;
    advance(pool, 20000).await?;
    let invited = smtp(&mail).await?;
    require(
        mail.complete(&policy(), HOST, &invited, "owned-bootstrap-password")
            .await
            .is_err(),
        "MLP020 invitation cannot clear forced change by reusing initial password",
    )?;
    require(checked(sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM platform_audit.management_events e JOIN platform_audit.management_requests r USING(request_id) WHERE e.payload->>'event'='flare.audit.staff_mail_delivery.v1' AND e.payload->>'action'='smtp_accepted' AND r.actor_id='system:staff-mail' AND e.source='platform-worker')").fetch_one(pool).await,"mail worker evidence read")?,"MLP018 SMTP evidence uses actual worker lease not staff recipient")?;
    require(checked(sqlx::query_scalar::<_,bool>("SELECT status='sent' AND payload IS NULL AND attempts=2 FROM platform_iam.staff_mail_outbox WHERE subject_id=$1").bind(target).fetch_one(pool).await,"mail accepted row")?,"MLP003 actual SMTP accepted and secret erased")?;
    require(
        mail.complete(&policy(), "other.localhost", &invited, "owned-new-password")
            .await
            .is_err(),
        "MLP004 wrong realm denied",
    )?;
    let resolved = policy();
    let (a, b) = tokio::join!(
        mail.complete(&resolved, HOST, &invited, "owned-new-password"),
        mail.complete(&resolved, HOST, &invited, "owned-new-password")
    );
    require(
        a.is_ok() != b.is_ok(),
        "MLP005 invitation consumed exactly once",
    )?;
    let state:bool=checked(sqlx::query_scalar("SELECT NOT COALESCE((attrs->>'must_change_password')::boolean,false) AND is_active FROM platform_iam.flare_iam_employees WHERE id=$1").bind(target).fetch_one(pool).await,"mail established state")?;
    require(
        state && actor(pool, target).await?.id == target,
        "MLP006 no auto grant or activation and next normal actor",
    )?;
    let before = token_count(pool).await?;
    checked(
        mail.request_reset(
            &policy(),
            HOST,
            "127.0.0.1",
            "unknown",
            "invitee@flare.localhost",
        )
        .await,
        "mail absent accepted",
    )?;
    checked(
        mail.request_reset(
            &policy(),
            HOST,
            "127.0.0.1",
            "mail_invitee",
            "wrong@flare.localhost",
        )
        .await,
        "mail wrong address accepted",
    )?;
    require(
        token_count(pool).await? == before,
        "MLP007 absent and wrong email produce no secret",
    )?;
    checked(
        mail.request_reset(
            &policy(),
            HOST,
            "127.0.0.1",
            "mail_invitee",
            "invitee@flare.localhost",
        )
        .await,
        "mail reset one",
    )?;
    let old = smtp(&mail).await?;
    checked(
        mail.request_reset(
            &policy(),
            HOST,
            "127.0.0.1",
            "mail_invitee",
            "invitee@flare.localhost",
        )
        .await,
        "mail reset two",
    )?;
    let current = smtp(&mail).await?;
    require(
        mail.complete(&policy(), HOST, &old, "owned-next-password")
            .await
            .is_err(),
        "MLP008 superseded link denied",
    )?;
    let before = token_count(pool).await?;
    checked(
        mail.request_reset(
            &policy(),
            HOST,
            "127.0.0.1",
            "mail_invitee",
            "invitee@flare.localhost",
        )
        .await,
        "mail quota accepted",
    )?;
    require(
        token_count(pool).await? == before,
        "MLP009 persistent account quota keeps generic outcome",
    )?;
    let before:String=checked(sqlx::query_scalar("SELECT jsonb_build_object('password',(SELECT password_hash FROM platform_iam.flare_iam_employees WHERE id=$1),'tokens',(SELECT jsonb_agg(t ORDER BY id) FROM platform_iam.staff_mail_tokens t),'sessions',(SELECT jsonb_agg(s ORDER BY sid) FROM platform_iam.flare_auth_refresh_sessions s),'outbox',(SELECT jsonb_agg(o ORDER BY version) FROM platform_iam.role_change_events o))::text").bind(target).fetch_one(pool).await,"mail pre rollback snapshot")?;
    exec(pool,"CREATE FUNCTION public.reject_mail_audit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.payload->>'aggregate'='staff_mail' AND NEW.payload->>'action'='password_replaced' THEN RAISE EXCEPTION 'fixture'; END IF; RETURN NEW; END $$; CREATE TRIGGER reject_mail_audit BEFORE INSERT ON platform_audit.management_events FOR EACH ROW EXECUTE FUNCTION public.reject_mail_audit();").await?;
    require(
        mail.complete(&policy(), HOST, &current, "owned-next-password")
            .await
            .is_err(),
        "MLP010 audit tail failure rolls back password consumption",
    )?;
    let after:String=checked(sqlx::query_scalar("SELECT jsonb_build_object('password',(SELECT password_hash FROM platform_iam.flare_iam_employees WHERE id=$1),'tokens',(SELECT jsonb_agg(t ORDER BY id) FROM platform_iam.staff_mail_tokens t),'sessions',(SELECT jsonb_agg(s ORDER BY sid) FROM platform_iam.flare_auth_refresh_sessions s),'outbox',(SELECT jsonb_agg(o ORDER BY version) FROM platform_iam.role_change_events o))::text").bind(target).fetch_one(pool).await,"mail post rollback snapshot")?;
    require(
        before == after,
        "MLP015 actual password token family and projection rollback equality",
    )?;
    exec(pool,"DROP TRIGGER reject_mail_audit ON platform_audit.management_events; DROP FUNCTION public.reject_mail_audit();").await?;
    checked(
        mail.complete(&policy(), HOST, &current, "owned-next-password")
            .await,
        "mail retry explicit after known rollback",
    )?;
    require(
        mail.complete(&policy(), HOST, &current, "owned-next-password")
            .await
            .is_err(),
        "MLP011 successful reset cannot replay",
    )?;
    let second = checked(
        sessions
            .login(target, None, "owned-next-password", "mail-mfa")
            .await,
        "mail normal post reset login",
    )?;
    let profile = |email: &str, current: Option<&str>| flare_admin_iam::api::Profile {
        display_name: "Mail invitee".into(),
        avatar: None,
        phone: None,
        email: Some(email.into()),
        password: None,
        current_password: current.map(str::to_owned),
    };
    let self_actor = actor(pool, target).await?;
    require(
        sessions
            .update_profile_in_session(
                &self_actor,
                profile("changed@flare.localhost", None),
                Some(&second.sid),
            )
            .await
            .is_err(),
        "MLP016 recovery email cannot change with only a stolen session",
    )?;
    checked(
        sessions
            .update_profile_in_session(
                &self_actor,
                profile("changed@flare.localhost", Some("owned-next-password")),
                Some(&second.sid),
            )
            .await,
        "mail authenticated email change",
    )?;
    checked(
        sessions
            .update_profile_in_session(
                &self_actor,
                profile("invitee@flare.localhost", Some("owned-next-password")),
                Some(&second.sid),
            )
            .await,
        "mail authenticated email restore",
    )?;
    require(
        sessions
            .update_profile_in_session(
                &self_actor,
                profile("changed@flare.localhost", Some("owned-next-password")),
                None,
            )
            .await
            .is_err(),
        "MLP017 email change requires a real interactive family",
    )?;
    let enrollment = checked(
        sessions
            .begin_mfa_enrollment(
                target,
                None,
                &second.sid,
                "owned-next-password",
                flare_admin_iam::api::Authenticator::Flare,
            )
            .await,
        "mail enable MFA",
    )?;
    let seed = enrollment
        .uri
        .expose_once(|uri| {
            uri.split("secret=")
                .nth(1)
                .and_then(|v| v.split('&').next())
                .and_then(|v| base32::decode(base32::Alphabet::RFC4648 { padding: false }, v))
        })
        .ok_or("mail seed")?;
    checked(
        sessions
            .confirm_mfa_enrollment(target, None, &second.sid, &otp(&seed, now(pool).await?))
            .await,
        "mail confirm MFA",
    )?;
    advance(pool, 3600001).await?;
    checked(
        mail.request_reset(
            &policy(),
            HOST,
            "127.0.0.1",
            "mail_invitee",
            "invitee@flare.localhost",
        )
        .await,
        "mail MFA recovery",
    )?;
    let reset = smtp(&mail).await?;
    checked(
        mail.complete(&policy(), HOST, &reset, "owned-final-password")
            .await,
        "mail reset with MFA",
    )?;
    require(
        matches!(
            sessions
                .begin_login(target, None, "owned-final-password", "mail-final", HOST)
                .await,
            Ok(LoginOutcome::Challenge(_))
        ),
        "MLP012 password recovery preserves second factor",
    )?;
    require(checked(sqlx::query_scalar::<_,bool>("SELECT NOT EXISTS(SELECT 1 FROM platform_iam.flare_auth_refresh_sessions WHERE user_id=$1 AND revoked_at IS NULL)").bind(target).fetch_one(pool).await,"mail old family revoked")?,"MLP013 reset revokes all existing sessions")?;
    checked(
        mail.request_reset(
            &policy(),
            HOST,
            "127.0.0.1",
            "mail_invitee",
            "invitee@flare.localhost",
        )
        .await,
        "mail expiry link",
    )?;
    let expired = smtp(&mail).await?;
    advance(pool, 900001).await?;
    require(
        mail.complete(&policy(), HOST, &expired, "owned-final-password")
            .await
            .is_err(),
        "MLP014 expired link denied",
    )?;
    checked(
        mail.request_reset(
            &policy(),
            HOST,
            "127.0.0.1",
            "mail_invitee",
            "invitee@flare.localhost",
        )
        .await,
        "mail terminal boundary intent",
    )?;
    // Fault fixture at the retry boundary; not a claim of nine actual sends.
    checked(sqlx::query("UPDATE platform_iam.staff_mail_outbox SET attempts=9 WHERE subject_id=$1 AND status='pending'").bind(target).execute(pool).await,"mail retry boundary fixture")?;
    let listener = checked(
        tokio::net::TcpListener::bind("127.0.0.1:0").await,
        "mail terminal refused socket",
    )?;
    let address = checked(listener.local_addr(), "mail terminal address")?;
    drop(listener);
    checked(
        mail.deliver_one(&checked(
            SmtpDelivery::controlled_loopback(address, "noreply@flare.localhost"),
            "mail terminal transport",
        )?)
        .await,
        "mail terminal attempt",
    )?;
    require(checked(sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM platform_iam.staff_mail_outbox WHERE subject_id=$1 AND status='failed' AND attempts=10 AND payload IS NULL AND lease_id IS NULL) AND EXISTS(SELECT 1 FROM platform_audit.management_events WHERE payload->>'event'='flare.audit.staff_mail_delivery.v1' AND payload->>'action'='delivery_failed')").bind(target).fetch_one(pool).await,"mail terminal state")?,"MLP019 bounded retry cap erases secret and records terminal failure")?;
    Ok(())
}
async fn http(pool: &PgPool) -> Check<()> {
    let (_server, url, client) = super::http_cases::server(pool).await?;
    let request = |path: &str| {
        client
            .post(format!("{url}/api/v1/admin{path}"))
            .header("host", HOST)
            .header("origin", "https://console.localhost")
    };
    let body = serde_json::json!({"username":"not-present","email":"nobody@flare.localhost"});
    let response = checked(
        request("/auth/password/request").json(&body).send().await,
        "mail HTTP request",
    )?;
    require(
        response.status() == 200
            && response
                .headers()
                .get("cache-control")
                .is_some_and(|v| v == "no-store")
            && response.headers().get("set-cookie").is_none(),
        "MLH001 recovery has uniform accepted no-store and no session",
    )?;
    let value: serde_json::Value = checked(response.json().await, "mail HTTP JSON")?;
    require(
        value["data"] == serde_json::json!({"accepted":true}),
        "MLH002 public result contains no identity or secret",
    )?;
    let response = checked(
        client
            .post(format!("{url}/api/v1/admin/auth/password/request"))
            .header("host", HOST)
            .header("origin", "https://evil.localhost")
            .json(&body)
            .send()
            .await,
        "mail wrong origin",
    )?;
    require(response.status() == 403, "MLH003 cross origin denied")?;
    let response = checked(
        request("/auth/password/complete")
            .json(&serde_json::json!({"token":"invalid","password":"owned-password"}))
            .send()
            .await,
        "mail invalid completion",
    )?;
    require(
        response.status() == 401 && response.headers().get("set-cookie").is_none(),
        "MLH004 invalid token produces no session",
    )?;
    let login = checked(
        request("/auth/session")
            .json(
                &serde_json::json!({"username":"mfa_owner","password":"owned-bootstrap-password"}),
            )
            .send()
            .await,
        "mail HTTP manager login",
    )?;
    let cookie = login
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| {
            v.to_str()
                .map(|v| v.split(';').next().unwrap_or("").to_owned())
                .map_err(|_| "mail cookie parse")
        })
        .collect::<Check<Vec<_>>>()?
        .join("; ");
    let login: serde_json::Value = checked(login.json().await, "mail manager JSON")?;
    let csrf = login["data"]["csrf_token"]
        .as_str()
        .ok_or("mail manager CSRF")?;
    let manager = StaffManagementCommandHandler::new(
        pool.clone(),
        checked(
            flare_admin_http::StaffKeys::from_signing_key(
                "iam-1",
                &ed25519_dalek::SigningKey::from_bytes(&[42; 32]),
            ),
            "mail HTTP keys",
        )?
        .projection_keys,
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    );
    let id:String=checked(sqlx::query_scalar("SELECT id FROM platform_iam.flare_iam_employees WHERE username='mfa_owner' AND tenant_id IS NULL").fetch_one(pool).await,"mail HTTP manager id")?;
    let target = checked(
        manager
            .create_employee(
                &actor(pool, &id).await?,
                &BindingScope::Platform,
                CreateEmployee {
                    username: "mail_http".into(),
                    display_name: "HTTP invite".into(),
                    password: "owned-bootstrap-password".into(),
                    avatar: None,
                    phone: None,
                    email: Some("http@flare.localhost".into()),
                },
            )
            .await,
        "mail HTTP target",
    )?;
    let target = target["id"].as_str().ok_or("mail HTTP target id")?;
    let path = format!("/rbac/employees/{target}/invitation");
    let no_csrf = checked(
        request(&path).header("cookie", &cookie).send().await,
        "mail invite without CSRF",
    )?;
    require(no_csrf.status() == 403, "MLH005 invitation requires CSRF")?;
    let response = checked(
        request(&path)
            .header("cookie", &cookie)
            .header("x-csrf-token", csrf)
            .send()
            .await,
        "mail HTTP invitation",
    )?;
    require(
        response.status() == 200,
        "MLH006 normal invitation commits under requesting manager audit",
    )?;
    require(checked(sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM platform_iam.staff_mail_outbox WHERE subject_id=$1 AND status='pending')").bind(target).fetch_one(pool).await,"mail HTTP durable row")?,"MLH007 invitation reports only durable queue intent")?;
    let keys = checked(
        flare_admin_http::StaffKeys::from_signing_key(
            "iam-1",
            &ed25519_dalek::SigningKey::from_bytes(&[42; 32]),
        ),
        "mail HTTP delivery keys",
    )?;
    let mail = StaffMail::new(
        pool.clone(),
        keys.projection_keys,
        flare_admin::bootstrap::wire::iam::host().unwrap(),
        Arc::new(checked(
            MailConfig::new(&STANDARD.encode([84; 32]), "https://console.localhost"),
            "mail HTTP delivery config",
        )?),
    );
    let token = smtp(&mail).await?;
    let response = checked(
        request("/auth/password/complete")
            .header("cookie", &cookie)
            .json(&serde_json::json!({"token":token,"password":"密密密密"}))
            .send()
            .await,
        "mail HTTP actual completion",
    )?;
    require(
        response.status() == 200 && response.headers().get("set-cookie").is_none(),
        "MLH008 public token consumption sets password without session",
    )?;
    require(checked(sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM platform_iam.flare_auth_refresh_sessions WHERE user_id=$1 AND revoked_at IS NULL)").bind(&id).fetch_one(pool).await,"mail ambient family read")?,"MLH009 ambient other-account cookie neither authorizes nor revokes during mail completion")?;
    Ok(())
}
