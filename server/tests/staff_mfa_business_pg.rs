//! Normal IAM owning UOW on one disposable, nonce-named database. No installed
//! database, HTTP stand-in, migration compatibility or R6 initialization claim.
#[path = "support/initial_schema_fixture.rs"]
mod initial_schema_fixture;

use base64::{Engine, engine::general_purpose::STANDARD};
use flare_admin_iam::api::{
    Authenticator, BoundStaffSessions, LoginChallenge, LoginOutcome, MfaCipher, Postgres,
    initialization,
};
use flare_admin_kernel::api::InTx;
use hmac::{Hmac, Mac};
use sha1::Sha1;
use sha2::Sha256;
use sqlx::{PgPool, Row};
use std::sync::Arc;
#[path = "support/staff_break_glass_pg.rs"]
mod break_glass_cases;
#[path = "support/staff_mfa_http.rs"]
mod http_cases;
#[path = "support/staff_jit_pg.rs"]
mod jit_cases;
#[path = "support/staff_mail_pg.rs"]
mod mail_cases;
#[path = "support/staff_mfa_reset_pg.rs"]
mod reset_cases;
#[path = "support/staff_session_http.rs"]
mod session_cases;

type Check<T> = Result<T, &'static str>;
fn checked<T, E>(r: Result<T, E>, id: &'static str) -> Check<T> {
    r.map_err(|_| id)
}
fn require(ok: bool, id: &'static str) -> Check<()> {
    if ok {
        if id.as_bytes().get(3).is_some_and(u8::is_ascii_digit) {
            println!("{id} PASS");
        }
        Ok(())
    } else {
        Err(id)
    }
}
async fn exec(pool: &PgPool, sql: &str) -> Check<()> {
    checked(sqlx::raw_sql(sql).execute(pool).await, "MFA fixture SQL")?;
    Ok(())
}
async fn advance(pool: &PgPool, ms: i64) -> Check<()> {
    checked(
        sqlx::query("UPDATE public.mfa_fixture_clock SET at_ms=at_ms+$1")
            .bind(ms)
            .execute(pool)
            .await,
        "MFA fixture clock",
    )?;
    Ok(())
}
async fn now(pool: &PgPool) -> Check<i64> {
    checked(
        sqlx::query_scalar("SELECT public.ms_now()")
            .fetch_one(pool)
            .await,
        "MFA clock read",
    )
}
/// The code a Flare 动态码 credential (SHA-256) expects.
fn otp(seed: &[u8], at: i64) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(seed).expect("test HMAC key");
    mac.update(&((at / 30000) as u64).to_be_bytes());
    truncate(&mac.finalize().into_bytes())
}
/// The code a Google or Microsoft Authenticator credential (SHA-1) expects.
fn otp_sha1(seed: &[u8], at: i64) -> String {
    let mut mac = Hmac::<Sha1>::new_from_slice(seed).expect("test HMAC key");
    mac.update(&((at / 30000) as u64).to_be_bytes());
    truncate(&mac.finalize().into_bytes())
}
fn truncate(bytes: &[u8]) -> String {
    let o = (bytes[bytes.len() - 1] & 15) as usize;
    format!(
        "{:06}",
        (u32::from_be_bytes(bytes[o..o + 4].try_into().unwrap()) & 0x7fff_ffff) % 1_000_000
    )
}
async fn challenge(owner: &BoundStaffSessions, id: &str) -> Check<LoginChallenge> {
    match checked(
        owner
            .begin_login(
                id,
                None,
                "owned-bootstrap-password",
                "mfa-owned",
                "console.localhost",
            )
            .await,
        "MFA challenge creation",
    )? {
        LoginOutcome::Challenge(c) => Ok(c),
        _ => Err("MFA password-only session issued"),
    }
}
async fn snapshot(pool: &PgPool) -> Check<String> {
    checked(sqlx::query_scalar("SELECT json_build_object(
 'credential',(SELECT json_agg(c ORDER BY user_id) FROM platform_iam.flare_staff_mfa_credentials c),
 'challenge',(SELECT json_agg(c ORDER BY challenge_hash) FROM platform_iam.flare_staff_mfa_challenges c),
 'recovery',(SELECT json_agg(r ORDER BY code_hash) FROM platform_iam.flare_staff_mfa_recovery r),
 'session',(SELECT json_agg(s ORDER BY sid) FROM platform_iam.flare_auth_refresh_sessions s),
 'revocations',(SELECT json_agg(s ORDER BY jti) FROM platform_iam.flare_auth_session_revocations s),
 'outbox',(SELECT json_agg(o ORDER BY version) FROM platform_iam.role_change_events o),
 'audit',(SELECT json_agg(e ORDER BY request_id,event_key) FROM platform_audit.management_events e))::text")
    .fetch_one(pool).await,"MFA private snapshot")
}

async fn business(pool: &PgPool, mode: u8) -> Check<()> {
    require(
        std::env::var("MFA_TEST_OWNED_CLUSTER").as_deref() == Ok("scan-platform-staff-reauth-v1"),
        "MFA requires an explicitly task-owned cluster",
    )?;
    checked(
        initial_schema_fixture::create(pool).await,
        "MFA current initial fixture",
    )?;
    let _id_lease = checked(
        flare_admin_iam::api::initialize(pool.clone()).await,
        "MFA ID lease fixture",
    )?;
    checked(
        flare_admin_iam::api::permission_catalog::sync(
            checked(pool.acquire().await, "MFA acquire")?,
            &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
        )
        .await,
        "MFA permission fixture",
    )?;
    // Clock advancement tests deterministic deadlines without a long sleep. This
    // function/table exist ONLY in this disposable fixture; not a wall-clock SLO.
    // Access tokens are signed on the wall clock and must outlive the database clock, so the
    // fixture clock may run at most one access lifetime (900 s) ahead of the wall clock. The MFA
    // scenario advances it by 930 s in all, so it starts ten minutes behind; the other scenarios
    // compare deadlines with the wall clock and start on it.
    let behind_ms = if mode == 0 { 600_000 } else { 0 };
    exec(pool,&format!("CREATE TABLE public.mfa_fixture_clock(at_ms bigint NOT NULL); INSERT INTO public.mfa_fixture_clock SELECT public.ms_now()-{behind_ms}; CREATE OR REPLACE FUNCTION public.ms_now() RETURNS bigint LANGUAGE sql VOLATILE AS $$ SELECT at_ms FROM public.mfa_fixture_clock $$;")).await?;
    let signing = ed25519_dalek::SigningKey::from_bytes(&[42; 32]);
    let keys = checked(
        flare_admin_http::StaffKeys::from_signing_key("iam-1", &signing),
        "MFA signing fixture",
    )?;
    let initialized = checked(
        initialization::initialize(
            pool,
            &flare_admin::bootstrap::wire::iam::host().unwrap(),
            "mfa_owner",
            "owned-bootstrap-password",
            &keys.projection_keys,
        )
        .await,
        "MFA owner fixture",
    )?;
    let id = initialized.admin_id;
    // MFA is tested on an established account; forced-password business has its
    // own suite. No role/seed shortcut is introduced into the production path.
    checked(sqlx::query("UPDATE platform_iam.flare_iam_employees SET attrs=attrs-'must_change_password' WHERE id=$1").bind(&id).execute(pool).await,"MFA established fixture")?;
    if mode == 5 {
        return reset_cases::run(pool, &keys, &id).await;
    }
    if mode == 6 {
        return session_cases::run(pool).await;
    }
    if mode == 3 {
        return break_glass_cases::run(pool, &keys, &id).await;
    }
    if mode == 2 {
        return mail_cases::run(pool, &keys, &id).await;
    }
    if mode == 1 {
        return jit_cases::run(pool, &keys, &id).await;
    }
    http_cases::run(pool).await?;
    let plain = BoundStaffSessions::new(
        pool.clone(),
        keys.signer.clone(),
        keys.projection_keys.clone(),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    );
    let cipher = Arc::new(checked(
        MfaCipher::from_base64(&STANDARD.encode([73; 32])),
        "MFA cipher fixture",
    )?);
    // Query routes may run on the SELECT-only reader login (the console does): its reads must not
    // take row locks. The fixture clock replaces ms_now(), so the reader needs to read it too.
    exec(
        pool,
        "GRANT SELECT ON public.mfa_fixture_clock TO platform_reader",
    )
    .await?;
    let reader_pool = checked(
        sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .after_connect(|conn, _| {
                Box::pin(async move {
                    sqlx::query("SET ROLE platform_reader")
                        .execute(conn)
                        .await
                        .map(|_| ())
                })
            })
            .connect_with(pool.connect_options().as_ref().clone())
            .await,
        "MFA reader pool",
    )?;
    let reader = BoundStaffSessions::new(
        reader_pool.clone(),
        keys.signer.clone(),
        keys.projection_keys.clone(),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    )
    .with_mfa_cipher(Some(cipher.clone()));
    let owner = BoundStaffSessions::new(
        pool.clone(),
        keys.signer,
        keys.projection_keys,
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    )
    .with_mfa_cipher(Some(cipher));
    let first = checked(
        owner
            .login(&id, None, "owned-bootstrap-password", "first")
            .await,
        "MFA initial session",
    )?;
    let other = checked(
        owner
            .login(&id, None, "owned-bootstrap-password", "other")
            .await,
        "MFA second session",
    )?;
    let identity = Postgres {
        pool: pool.clone(),
        host: flare_admin::bootstrap::wire::iam::host().unwrap(),
    };
    let actor = checked(identity.authority(&id, None).await, "MFA actual actor")?.actor(
        &id,
        &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
    );
    let before = snapshot(pool).await?;
    require(
        owner
            .begin_mfa_enrollment(
                &id,
                None,
                &first.sid,
                "wrong-password",
                Authenticator::Flare,
            )
            .await
            .is_err(),
        "MFP001 wrong password denied",
    )?;
    let attempts: i32 = checked(
        sqlx::query_scalar("SELECT attempts FROM platform_iam.flare_login_attempts WHERE key=$1")
            .bind(format!("staff_mfa_password/{id}"))
            .fetch_one(pool)
            .await,
        "MFA attempts read",
    )?;
    require(
        attempts == 1 && snapshot(pool).await? != before,
        "MFP002 password rejection persisted",
    )?;
    let pending = checked(
        owner
            .begin_mfa_enrollment(
                &id,
                None,
                &first.sid,
                "owned-bootstrap-password",
                Authenticator::Flare,
            )
            .await,
        "MFA enrollment",
    )?;
    let seed = pending
        .uri
        .expose_once(|uri| {
            uri.split("secret=")
                .nth(1)
                .and_then(|v| v.split('&').next())
                .and_then(|v| base32::decode(base32::Alphabet::RFC4648 { padding: false }, v))
        })
        .ok_or("MFA provisioning seed")?;
    let row=checked(sqlx::query("SELECT secret_cipher,credential_id FROM platform_iam.flare_staff_mfa_credentials WHERE user_id=$1").bind(&id).fetch_one(pool).await,"MFA cipher row")?;
    let encrypted: Vec<u8> = row.get("secret_cipher");
    require(
        encrypted.len() == 61 && !encrypted.windows(seed.len()).any(|v| v == seed),
        "MFP003 ciphertext only",
    )?;
    require(
        owner
            .confirm_mfa_enrollment(&id, None, &other.sid, &otp(&seed, now(pool).await?))
            .await
            .is_err(),
        "MFP004 enrollment family bound",
    )?;
    require(
        owner
            .confirm_mfa_enrollment(&id, None, &first.sid, "invalid")
            .await
            .is_err(),
        "MFP005 enrollment invalid code",
    )?;
    let codes = checked(
        owner
            .confirm_mfa_enrollment(&id, None, &first.sid, &otp(&seed, now(pool).await?))
            .await,
        "MFA confirm",
    )?;
    require(codes.codes.len() == 8, "MFP006 recovery codes once")?;
    let status = checked(
        owner.mfa_status(&id, None, &first.sid).await,
        "MFA enabled status",
    )?;
    require(
        status.enabled
            && status.authenticator == Some("flare")
            && status.recovery_codes_remaining == 8
            && status.verified_until.is_some(),
        "MFP007 enabled freshness",
    )?;
    let read = checked(
        reader.mfa_status(&id, None, &first.sid).await,
        "MFP007b status on the reader login",
    )?;
    require(
        read.enabled && read.authenticator == Some("flare") && read.recovery_codes_remaining == 8,
        "MFP007b status reads on the SELECT-only login",
    )?;
    checked(
        reader.jit_options(&actor, &first.sid).await,
        "MFP007c JIT options read on the SELECT-only login",
    )?;
    checked(
        reader.list_jit(&actor, &first.sid, None).await,
        "MFP007d JIT requests read on the SELECT-only login",
    )?;
    reader_pool.close().await;
    require(
        plain
            .login(&id, None, "owned-bootstrap-password", "bypass")
            .await
            .is_err(),
        "MFP008 password-only owner fails closed",
    )?;
    require(
        plain
            .begin_login(
                &id,
                None,
                "owned-bootstrap-password",
                "no-key",
                "console.localhost",
            )
            .await
            .is_err(),
        "MFP009 missing encryption key fails closed",
    )?;
    require(
        owner.mfa_status(&id, None, &other.sid).await.is_err(),
        "MFP010 other family revoked",
    )?;
    let c = challenge(&owner, &id).await?;
    require(
        owner
            .complete_mfa_login(&c.challenge, &c.csrf, "other.localhost", &codes.codes[0])
            .await
            .is_err(),
        "MFP011 challenge realm bound",
    )?;
    require(
        owner
            .complete_mfa_login(
                &c.challenge,
                &"A".repeat(43),
                "console.localhost",
                &codes.codes[0],
            )
            .await
            .is_err(),
        "MFP012 challenge CSRF bound",
    )?;
    require(
        owner
            .complete_mfa_login(
                &c.challenge,
                &c.csrf,
                "console.localhost",
                &otp(&seed, now(pool).await?),
            )
            .await
            .is_err(),
        "MFP013 accepted TOTP cannot replay",
    )?;
    advance(pool, 30_000).await?;
    let code = otp(&seed, now(pool).await?);
    let (a, b) = tokio::join!(
        owner.complete_mfa_login(&c.challenge, &c.csrf, "console.localhost", &code),
        owner.complete_mfa_login(&c.challenge, &c.csrf, "console.localhost", &code)
    );
    require(
        a.is_ok() != b.is_ok(),
        "MFP014 concurrent challenge consumed once",
    )?;
    let session = checked(a.or(b), "MFA successful challenge")?;
    let verified: Option<i64> = checked(
        sqlx::query_scalar(
            "SELECT mfa_verified_at FROM platform_iam.flare_auth_refresh_sessions WHERE sid=$1",
        )
        .bind(&session.sid)
        .fetch_one(pool)
        .await,
        "MFA assurance read",
    )?;
    let rotated = checked(
        owner.rotate(&session.refresh, &session.csrf, None).await,
        "MFA refresh",
    )?;
    let after: Option<i64> = checked(
        sqlx::query_scalar(
            "SELECT mfa_verified_at FROM platform_iam.flare_auth_refresh_sessions WHERE sid=$1",
        )
        .bind(&session.sid)
        .fetch_one(pool)
        .await,
        "MFA assurance after refresh",
    )?;
    require(
        after == verified && rotated.sid == session.sid,
        "MFP015 refresh preserves assurance timestamp",
    )?;
    // Command assurance: a fresh MFA session is assured for one command, rechecked before the
    // host acts; a different command, an empty id or a stale session is refused.
    let credential: String = row.get("credential_id");
    let assured = checked(
        owner
            .command_assurance(&id, None, &rotated.sid, "cmd-1")
            .await,
        "MFA command assurance",
    )?;
    require(
        assured.verified_at_ms() == verified.unwrap_or_default()
            && assured.credential_revision().parse::<i64>().is_ok()
            && assured.credential_id() == credential
            && assured.now_ms() == now(pool).await?,
        "MFP040 assurance carries the verified credential",
    )?;
    // The recheck runs in the host's command transaction and keeps the session and credential
    // rows locked until it commits: a concurrent MFA change waits for the command.
    let mut command = checked(pool.begin().await, "MFA host command transaction")?;
    checked(
        owner
            .recheck_command_assurance_in(
                &mut InTx::of(&mut command),
                &id,
                None,
                &rotated.sid,
                "cmd-1",
                &assured,
            )
            .await,
        "MFA command recheck",
    )?;
    let reset = tokio::spawn({
        let (pool, id) = (pool.clone(), id.clone());
        async move {
            sqlx::query(
                "UPDATE platform_iam.flare_staff_mfa_credentials SET enabled_at=enabled_at WHERE user_id=$1",
            )
            .bind(id)
            .execute(&pool)
            .await
        }
    });
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    require(
        !reset.is_finished(),
        "MFP044 an MFA change waits for the assured command",
    )?;
    require(
        owner
            .recheck_command_assurance_in(
                &mut InTx::of(&mut command),
                &id,
                None,
                &rotated.sid,
                "cmd-2",
                &assured,
            )
            .await
            .is_err()
            && owner
                .command_assurance(&id, None, &rotated.sid, "")
                .await
                .is_err(),
        "MFP041 assurance bound to its command",
    )?;
    checked(command.commit().await, "MFA host command commit")?;
    checked(
        checked(reset.await, "MFA change task")?,
        "MFA change after the command",
    )?;
    let evidence: i64 = checked(
        sqlx::query_scalar(
            "SELECT count(*) FROM platform_audit.management_events
             WHERE payload->>'aggregate'='staff_command_assurance' AND payload->>'aggregate_id'='cmd-1'",
        )
        .fetch_one(pool)
        .await,
        "MFA assurance evidence",
    )?;
    require(evidence == 2, "MFP042 issue and recheck are audited")?;
    // A database error inside the recheck's savepoint (its audit insert faults) fails the
    // recheck and rolls back only the savepoint: the host's transaction stays usable.
    let faulted = checked(
        owner
            .command_assurance(&id, None, &rotated.sid, "cmd-fault")
            .await,
        "MFA command assurance before fault",
    )?;
    exec(pool,"CREATE FUNCTION public.mfa_recheck_fail() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'owned MFA recheck fault'; END $$; CREATE TRIGGER mfa_recheck_fail BEFORE INSERT ON platform_audit.management_events FOR EACH ROW WHEN (NEW.payload->>'aggregate_id'='cmd-fault') EXECUTE FUNCTION public.mfa_recheck_fail();").await?;
    let mut command = checked(pool.begin().await, "MFA faulted host transaction")?;
    require(
        owner
            .recheck_command_assurance_in(
                &mut InTx::of(&mut command),
                &id,
                None,
                &rotated.sid,
                "cmd-fault",
                &faulted,
            )
            .await
            .is_err(),
        "MFP045 a faulted recheck fails",
    )?;
    checked(
        sqlx::query("INSERT INTO platform_kernel.consumer_health(name,recorded,last_received_at) VALUES('mfa-host-write',1,0)")
            .execute(&mut *command)
            .await,
        "MFP046 host transaction usable after a faulted recheck",
    )?;
    checked(command.commit().await, "MFA faulted host commit")?;
    exec(pool,"DROP TRIGGER mfa_recheck_fail ON platform_audit.management_events; DROP FUNCTION public.mfa_recheck_fail();").await?;
    let kept: bool = checked(
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM platform_kernel.consumer_health WHERE name='mfa-host-write')",
        )
        .fetch_one(pool)
        .await,
        "MFA host write read",
    )?;
    require(kept, "MFP047 the host's own write commits")?;
    // Without the fault the same recheck passes: the refusal above came from the database.
    let mut command = checked(pool.begin().await, "MFA unfaulted host transaction")?;
    checked(
        owner
            .recheck_command_assurance_in(
                &mut InTx::of(&mut command),
                &id,
                None,
                &rotated.sid,
                "cmd-fault",
                &faulted,
            )
            .await,
        "MFP048 the recheck passes once the fault is gone",
    )?;
    checked(command.commit().await, "MFA unfaulted host commit")?;
    advance(pool, 300_001).await?;
    require(
        owner
            .command_assurance(&id, None, &rotated.sid, "cmd-3")
            .await
            .is_err(),
        "MFP043 stale MFA cannot assure a command",
    )?;
    require(
        identity
            .issue_personal_token_for_session(
                &actor,
                "fresh-only",
                &"a".repeat(64),
                now(pool).await? + 60000,
                Some(&rotated.sid),
            )
            .await
            .is_err(),
        "MFP016 stale MFA cannot issue PAT",
    )?;
    let rotated = checked(
        owner.rotate(&rotated.refresh, &rotated.csrf, None).await,
        "MFA stale freshness refresh",
    )?;
    require(
        checked(
            owner.mfa_status(&id, None, &rotated.sid).await,
            "MFA stale status",
        )?
        .verified_until
        .is_none(),
        "MFP017 refresh does not renew freshness",
    )?;
    checked(
        owner
            .verify_mfa(&id, None, &rotated.sid, &codes.codes[0])
            .await,
        "MFA recovery step up",
    )?;
    require(
        owner
            .verify_mfa(&id, None, &rotated.sid, &codes.codes[0])
            .await
            .is_err(),
        "MFP018 recovery single use",
    )?;
    checked(
        identity
            .issue_personal_token_for_session(
                &actor,
                "fresh-only",
                &"a".repeat(64),
                now(pool).await? + 60000,
                Some(&rotated.sid),
            )
            .await,
        "MFA fresh PAT",
    )?;
    require(
        checked(
            owner.mfa_status(&id, None, &rotated.sid).await,
            "MFA fresh status",
        )?
        .recovery_codes_remaining
            == 7,
        "MFP019 recovery consumption durable",
    )?;
    let c = challenge(&owner, &id).await?;
    for _ in 0..5 {
        require(
            owner
                .complete_mfa_login(&c.challenge, &c.csrf, "console.localhost", "invalid")
                .await
                .is_err(),
            "MFA rejection",
        )?;
    }
    let failures: i16 = checked(
        sqlx::query_scalar(
            "SELECT failed_attempts FROM platform_iam.flare_staff_mfa_credentials WHERE user_id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await,
        "MFA failed counter",
    )?;
    require(
        failures == 5
            && owner
                .verify_mfa(&id, None, &rotated.sid, &codes.codes[1])
                .await
                .is_err(),
        "MFP020 credential-wide cooldown persists",
    )?;
    advance(pool, 300_001).await?;
    // A tail audit failure must restore recovery, timestamp and all side effects.
    exec(pool,"CREATE FUNCTION public.mfa_tail_fail() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'owned MFA audit fault'; END $$; CREATE TRIGGER mfa_tail_fail BEFORE INSERT ON platform_audit.management_events FOR EACH ROW EXECUTE FUNCTION public.mfa_tail_fail();").await?;
    let before = snapshot(pool).await?;
    require(
        owner
            .verify_mfa(&id, None, &rotated.sid, &codes.codes[1])
            .await
            .is_err(),
        "MFP021 audit tail rejection",
    )?;
    require(
        snapshot(pool).await? == before,
        "MFP022 rejected tail rolls back recovery and freshness",
    )?;
    exec(pool,"DROP TRIGGER mfa_tail_fail ON platform_audit.management_events; DROP FUNCTION public.mfa_tail_fail();").await?;
    checked(
        owner
            .verify_mfa(&id, None, &rotated.sid, &codes.codes[1])
            .await,
        "MFA recovered after audit failure",
    )?;
    let expired = challenge(&owner, &id).await?;
    advance(pool, 300_001).await?;
    require(
        owner
            .complete_mfa_login(
                &expired.challenge,
                &expired.csrf,
                "console.localhost",
                &codes.codes[2],
            )
            .await
            .is_err(),
        "MFP023 challenge expiry enforced",
    )?;
    let c = challenge(&owner, &id).await?;
    let before = snapshot(pool).await?;
    exec(pool,"CREATE FUNCTION public.mfa_outbox_fail() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'owned MFA publication fault'; END $$; CREATE TRIGGER mfa_outbox_fail BEFORE INSERT ON platform_iam.role_change_events FOR EACH ROW EXECUTE FUNCTION public.mfa_outbox_fail();").await?;
    require(
        owner
            .complete_mfa_login(&c.challenge, &c.csrf, "console.localhost", &codes.codes[2])
            .await
            .is_err(),
        "MFP024 publication tail rejection",
    )?;
    require(
        snapshot(pool).await? == before,
        "MFP025 challenge session and factor rollback together",
    )?;
    exec(pool,"DROP TRIGGER mfa_outbox_fail ON platform_iam.role_change_events; DROP FUNCTION public.mfa_outbox_fail();").await?;
    checked(
        owner
            .complete_mfa_login(&c.challenge, &c.csrf, "console.localhost", &codes.codes[2])
            .await,
        "MFA challenge after rollback",
    )?;
    checked(
        owner
            .disable_mfa(
                &id,
                None,
                &rotated.sid,
                "owned-bootstrap-password",
                &codes.codes[3],
            )
            .await,
        "MFA disable",
    )?;
    require(
        !checked(
            owner.mfa_status(&id, None, &rotated.sid).await,
            "MFA disabled status",
        )?
        .enabled,
        "MFP026 disable committed",
    )?;
    require(
        matches!(
            owner
                .begin_login(
                    &id,
                    None,
                    "owned-bootstrap-password",
                    "normal-again",
                    "console.localhost"
                )
                .await,
            Ok(LoginOutcome::Session(_))
        ),
        "MFP027 password login restored after authenticated disable",
    )?;
    Ok(())
}

#[tokio::test]
#[ignore = "explicit local PostgreSQL superuser URL; creates and drops ONLY its own nonce DB"]
async fn staff_mfa_persistent_business() {
    owned_case(0).await;
}
#[tokio::test]
#[ignore = "explicit local PostgreSQL URL; fresh nonce-owned JIT functional fixture only"]
async fn staff_jit_persistent_business() {
    owned_case(1).await;
}
#[tokio::test]
#[ignore = "explicit local PostgreSQL URL; nonce-owned IAM + controlled loopback SMTP only"]
async fn staff_mail_persistent_business() {
    owned_case(2).await;
}
#[tokio::test]
#[ignore = "explicit local PostgreSQL URL; nonce-owned critical login audit only"]
async fn staff_break_glass_business() {
    owned_case(3).await;
}
#[tokio::test]
#[ignore = "explicit local PostgreSQL URL; nonce-owned staff MFA recovery only"]
async fn staff_mfa_admin_reset_business() {
    owned_case(5).await;
}
#[tokio::test]
#[ignore = "explicit local PostgreSQL URL; nonce-owned cookie session through the crate router"]
async fn staff_cookie_session_http() {
    owned_case(6).await;
}
async fn owned_case(mode: u8) {
    let result = async {
        let url =
            std::env::var("MFA_TEST_ADMIN_URL").map_err(|_| "MFA explicit admin URL required")?;
        let admin = checked(PgPool::connect(&url).await, "MFA admin connect")?;
        let db = format!("flare_mfa_test_{}", uuid::Uuid::new_v4().simple());
        checked(
            sqlx::query(&format!("CREATE DATABASE {db}"))
                .execute(&admin)
                .await,
            "MFA create own fixture",
        )?;
        let marker = format!("codex-mfa-business:{db}");
        let comment = checked(
            sqlx::query(&format!("COMMENT ON DATABASE {db} IS '{marker}'"))
                .execute(&admin)
                .await,
            "MFA ownership marker",
        );
        let mut options: sqlx::postgres::PgConnectOptions =
            checked(url.parse(), "MFA URL options")?;
        options = options.database(&db);
        let pool = checked(
            sqlx::postgres::PgPoolOptions::new()
                .max_connections(8)
                .connect_with(options)
                .await,
            "MFA owned pool",
        )?;
        let outcome = match comment {
            Ok(_) => business(&pool, mode).await,
            Err(e) => Err(e),
        };
        pool.close().await;
        let actual: Option<String> = checked(
            sqlx::query_scalar(
                "SELECT shobj_description(oid,'pg_database') FROM pg_database WHERE datname=$1",
            )
            .bind(&db)
            .fetch_one(&admin)
            .await,
            "MFA cleanup ownership",
        )?;
        if actual.as_deref() != Some(&marker) {
            return Err("MFA cleanup refused: foreign DB");
        }
        checked(
            sqlx::query(&format!("DROP DATABASE {db} WITH (FORCE)"))
                .execute(&admin)
                .await,
            "MFA exact fixture cleanup",
        )
        .inspect_err(|_| {
            if let Err(id) = outcome {
                eprintln!("{id}");
            }
        })?;
        admin.close().await;
        outcome
    }
    .await;
    if let Err(id) = result {
        panic!("{id}");
    }
}
