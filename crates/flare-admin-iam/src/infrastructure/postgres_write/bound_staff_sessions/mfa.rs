//! IAM owning transactions: never deliver a challenge, recovery code or session before COMMIT.
use super::*;
use crate::domain::aggregate::mfa::{
    Authenticator, MFA_FRESHNESS_MS, MfaAttemptState, MfaDecision, TotpSecret,
};
use zeroize::Zeroizing;

const CHALLENGE_MS: i64 = 300_000;
const RECOVERY_PREFIX: &str = "recovery_";

pub enum LoginOutcome {
    Session(Box<IssuedSession>),
    Challenge(LoginChallenge),
}
// No Debug/Serialize: the HTTP boundary explicitly selects one-time fields.
pub struct LoginChallenge {
    pub challenge: String,
    pub csrf: String,
    pub expires_at: i64,
}
pub struct Enrollment {
    pub uri: crate::domain::aggregate::mfa::ProvisioningUri,
    pub expires_at: i64,
}
pub struct RecoveryCodes {
    pub codes: Zeroizing<Vec<String>>,
}
#[derive(serde::Serialize)]
pub struct MfaStatus {
    pub configured: bool,
    pub enabled: bool,
    /// The app the enabled credential was bound with: `google`, `microsoft` or `flare`.
    pub authenticator: Option<&'static str>,
    pub enrollment_expires_at: Option<i64>,
    pub verified_until: Option<i64>,
    pub recovery_codes_remaining: i64,
}

pub(super) async fn enabled_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
) -> Result<bool> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.flare_staff_mfa_credentials WHERE user_id=$1 AND enabled_at IS NOT NULL)")
        .bind(subject).fetch_one(&mut **tx).await.map_err(|_|Error::Unavailable)
}

/// Used inside refresh/PAT owning transactions, never an untrusted freshness claim.
pub async fn require_assured_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    sid: &str,
) -> Result<()> {
    require_session(tx, subject, tenant, sid, false).await
}
pub async fn require_fresh_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    sid: &str,
) -> Result<()> {
    require_session(tx, subject, tenant, sid, true).await
}

pub(in crate::infrastructure) async fn require_enabled_fresh_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    sid: &str,
) -> Result<()> {
    if !enabled_in_tx(tx, subject).await? {
        return Err(Error::Forbidden);
    }
    require_fresh_in_tx(tx, subject, tenant, sid).await
}
async fn require_session(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    sid: &str,
    fresh: bool,
) -> Result<()> {
    let valid:bool=sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM platform_iam.flare_staff_mfa_credentials c
        WHERE c.user_id=$1 AND c.enabled_at IS NOT NULL AND NOT EXISTS(
          SELECT 1 FROM platform_iam.flare_auth_refresh_sessions s WHERE s.sid=$2 AND s.user_id=c.user_id
          AND s.revoked_at IS NULL AND s.mfa_credential_id=c.credential_id
          AND s.scope_tenant_id IS NOT DISTINCT FROM $5
          AND public.ms_now()>=s.created_at
          AND public.ms_now()<LEAST(s.last_rotated_at+43200000,s.created_at+604800000)
          AND s.mfa_verified_at>=c.enabled_at AND s.mfa_verified_at<=public.ms_now()
          AND (NOT $3 OR (public.ms_now()<s.mfa_verified_at+$4 AND s.access_expires_at>public.ms_now()
          AND NOT EXISTS(SELECT 1 FROM platform_iam.flare_auth_session_revocations r WHERE r.jti=s.access_jti)))))")
        .bind(subject).bind(sid).bind(fresh).bind(MFA_FRESHNESS_MS).bind(tenant)
        .fetch_one(&mut **tx).await.map_err(|_|Error::Unavailable)?;
    if valid {
        Ok(())
    } else if fresh {
        Err(Error::Forbidden)
    } else {
        Err(Error::Unauthorized)
    }
}

struct StoredCredential {
    id: String,
    cipher: Vec<u8>,
    authenticator: Authenticator,
    enabled: Option<i64>,
    enrollment_sid: Option<String>,
    expires: Option<i64>,
    state: MfaAttemptState,
}
async fn credential(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
) -> Result<Option<StoredCredential>> {
    let row = sqlx::query(
        "SELECT * FROM platform_iam.flare_staff_mfa_credentials WHERE user_id=$1 FOR UPDATE",
    )
    .bind(subject)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| Error::Unavailable)?;
    row.map(|r| {
        Ok(StoredCredential {
            id: r.get("credential_id"),
            cipher: r.get("secret_cipher"),
            authenticator: Authenticator::parse(r.get("authenticator"))
                .map_err(|_| Error::Unavailable)?,
            enabled: r.get("enabled_at"),
            enrollment_sid: r.get("enrollment_sid"),
            expires: r.get("enrollment_expires_at"),
            state: MfaAttemptState::restore(
                u8::try_from(r.get::<i16, _>("failed_attempts")).map_err(|_| Error::Unavailable)?,
                r.get("locked_until_ms"),
                r.get("last_observed_ms"),
                r.get::<Option<i64>, _>("last_accepted_step")
                    .map(u64::try_from)
                    .transpose()
                    .map_err(|_| Error::Unavailable)?,
            )
            .map_err(|_| Error::Unavailable)?,
        })
    })
    .transpose()
}
async fn save_state(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    id: &str,
    state: MfaAttemptState,
) -> Result<()> {
    let n=sqlx::query("UPDATE platform_iam.flare_staff_mfa_credentials SET failed_attempts=$3,
       locked_until_ms=$4,last_observed_ms=$5,last_accepted_step=$6 WHERE user_id=$1 AND credential_id=$2")
        .bind(subject).bind(id).bind(i16::from(state.failed_attempts())).bind(state.locked_until_ms())
        .bind(state.last_observed_ms()).bind(state.last_accepted_step().map(i64::try_from).transpose().map_err(|_|Error::Unavailable)?)
        .execute(&mut **tx).await.map_err(|_|Error::Unavailable)?.rows_affected();
    if n == 1 {
        Ok(())
    } else {
        Err(Error::Unauthorized)
    }
}
async fn verify_factor(
    owner: &BoundStaffSessions,
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    c: &StoredCredential,
    code: &str,
    now: i64,
    allow_recovery: bool,
) -> Result<bool> {
    let secret = owner.mfa_cipher.as_ref().ok_or(Error::Unavailable)?.open(
        subject,
        &c.id,
        &c.cipher,
        c.authenticator,
    )?;
    // Recovery is high-entropy, single-use, and shares the credential-wide cooldown.
    if allow_recovery
        && code
            .strip_prefix(RECOVERY_PREFIX)
            .is_some_and(crate::domain::aggregate::staff_session::canonical_csrf_nonce)
        && c.state.locked_until_ms().is_none_or(|until| now >= until)
        && now >= c.state.last_observed_ms()
    {
        let n=sqlx::query("DELETE FROM platform_iam.flare_staff_mfa_recovery WHERE credential_id=$1 AND code_hash=$2")
            .bind(&c.id).bind(fingerprint(code)).execute(&mut **tx).await.map_err(|_|Error::Unavailable)?.rows_affected();
        if n == 1 {
            let next = MfaAttemptState::restore(0, None, now, c.state.last_accepted_step())
                .map_err(|_| Error::Unavailable)?;
            save_state(tx, subject, &c.id, next).await?;
            return Ok(true);
        }
    }
    let intent = c
        .state
        .plan_verification(&secret, code, now)
        .map_err(|_| Error::Unauthorized)?;
    save_state(tx, subject, &c.id, intent.next_state()).await?;
    Ok(matches!(intent.decision(), MfaDecision::Accepted { .. }))
}
async fn audit(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    id: &str,
    action: &str,
) -> Result<()> {
    flare_admin_audit::api::transaction::staff_mfa_effect(tx, subject, tenant, id, action).await
}
// Password reauthentication is bounded even for a caller holding a live cookie.
// The caller commits a rejection so five wrong guesses cannot be rolled back.
pub(super) async fn reauthenticate(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    password: &str,
    hash: &str,
) -> Result<bool> {
    // Normal login keys always contain a realm ':' separator; this private,
    // canonical-numeric-subject key cannot alias a tenant's chosen username.
    let key = format!("staff_mfa_password/{subject}");
    let attempts:i32=sqlx::query_scalar("INSERT INTO platform_iam.flare_login_attempts AS a(key,attempts,window_at)
        VALUES($1,1,public.ms_now()) ON CONFLICT(key) DO UPDATE SET
        attempts=CASE WHEN a.window_at<public.ms_now()-300000 THEN 1 ELSE LEAST(a.attempts+1,6) END,
        window_at=CASE WHEN a.window_at<public.ms_now()-300000 THEN public.ms_now() ELSE a.window_at END RETURNING attempts")
        .bind(&key).fetch_one(&mut **tx).await.map_err(|_|Error::Unavailable)?;
    if attempts > 5
        || !flare_admin_iam::application::handlers::command::crypto::verify_password(password, hash)
            .await
    {
        return Ok(false);
    }
    sqlx::query("DELETE FROM platform_iam.flare_login_attempts WHERE key=$1")
        .bind(key)
        .execute(&mut **tx)
        .await
        .map_err(|_| Error::Unavailable)?;
    Ok(true)
}
pub(in crate::infrastructure) async fn lock_interactive(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    sid: &str,
    allow_password_change: bool,
) -> Result<(i64, String)> {
    lock_employee(tx, subject).await?;
    check_interactive(tx, subject, tenant, sid, allow_password_change).await
}
/// The same checks as [`lock_interactive`] without row locks, for reads: a query route may run
/// on a SELECT-only login, where `FOR UPDATE` is refused.
pub(in crate::infrastructure) async fn check_interactive(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    sid: &str,
    allow_password_change: bool,
) -> Result<(i64, String)> {
    let username: String = sqlx::query_scalar(
        "SELECT username FROM platform_iam.flare_iam_employees WHERE id=$1 AND is_active",
    )
    .bind(subject)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| Error::Unavailable)?
    .ok_or(Error::Unauthorized)?;
    let authority = current_codes(tx, subject, tenant).await?;
    if authority.must_change_password {
        if !allow_password_change {
            return Err(Error::Forbidden);
        }
    } else if authority.role_ids.is_empty() {
        return Err(Error::Forbidden);
    }
    let live: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM platform_iam.flare_auth_refresh_sessions s
       WHERE sid=$1 AND user_id=$2 AND scope_tenant_id IS NOT DISTINCT FROM $3 AND revoked_at IS NULL
       AND access_expires_at>public.ms_now() AND public.ms_now()>=created_at
       AND public.ms_now()<LEAST(last_rotated_at+43200000,created_at+604800000)
       AND NOT EXISTS(SELECT 1 FROM platform_iam.flare_auth_session_revocations r WHERE r.jti=s.access_jti))",
    )
    .bind(sid)
    .bind(subject)
    .bind(tenant)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| Error::Unavailable)?;
    if !live {
        return Err(Error::Unauthorized);
    }
    Ok((authority.now_ms, username))
}
async fn revoke_others(tx: &mut Transaction<'_, Postgres>, subject: &str, sid: &str) -> Result<()> {
    sqlx::query("INSERT INTO platform_iam.flare_auth_session_revocations(jti,expires_at)
       SELECT access_jti,access_expires_at FROM platform_iam.flare_auth_refresh_sessions
       WHERE user_id=$1 AND sid<>$2 AND revoked_at IS NULL AND access_expires_at>public.ms_now() ON CONFLICT DO NOTHING")
        .bind(subject).bind(sid).execute(&mut **tx).await.map_err(|_|Error::Unavailable)?;
    sqlx::query("UPDATE platform_iam.flare_auth_refresh_sessions SET revoked_at=public.ms_now() WHERE user_id=$1 AND sid<>$2 AND revoked_at IS NULL")
        .bind(subject).bind(sid).execute(&mut **tx).await.map_err(|_|Error::Unavailable)?;
    sqlx::query("UPDATE platform_iam.flare_auth_personal_tokens SET revoked_at=public.ms_now() WHERE user_id=$1 AND revoked_at IS NULL")
        .bind(subject).execute(&mut **tx).await.map_err(|_|Error::Unavailable)?;
    Ok(())
}
impl BoundStaffSessions {
    pub async fn begin_login(
        &self,
        subject: &str,
        tenant: Option<&str>,
        password: &str,
        attempt_key: &str,
        realm_host: &str,
    ) -> Result<LoginOutcome> {
        let has_mfa:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.flare_staff_mfa_credentials WHERE user_id=$1 AND enabled_at IS NOT NULL)")
            .bind(subject).fetch_one(&self.pool).await.map_err(|_|Error::Unavailable)?;
        if !has_mfa {
            return self
                .login(subject, tenant, password, attempt_key)
                .await
                .map(|s| LoginOutcome::Session(Box::new(s)));
        }
        if realm_host.is_empty() || realm_host.len() > 253 {
            return Err(Error::Unauthorized);
        }
        let mut tx = self.transaction().await?;
        RoleBundleTransaction::lock(&mut tx).await?;
        let (home, hash) = lock_employee(&mut tx, subject).await?;
        if home.as_deref() != tenant
            || !flare_admin_iam::application::handlers::command::crypto::verify_password(
                password, &hash,
            )
            .await
        {
            return Err(Error::Unauthorized);
        }
        let authority = current_codes(&mut tx, subject, tenant).await?;
        let c = credential(&mut tx, subject)
            .await?
            .filter(|c| c.enabled.is_some())
            .ok_or(Error::Unauthorized)?;
        self.mfa_cipher.as_ref().ok_or(Error::Unavailable)?.open(
            subject,
            &c.id,
            &c.cipher,
            c.authenticator,
        )?;
        let now = authority.now_ms;
        sqlx::query("DELETE FROM platform_iam.flare_staff_mfa_challenges WHERE user_id=$1 AND (expires_at<=$2 OR consumed_at IS NOT NULL)")
            .bind(subject).bind(now).execute(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM platform_iam.flare_staff_mfa_challenges WHERE user_id=$1",
        )
        .bind(subject)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| Error::Unavailable)?;
        if count >= 5 {
            return Err(Error::Forbidden);
        }
        let challenge = random_nonce();
        let csrf = random_nonce();
        let expires_at = now.checked_add(CHALLENGE_MS).ok_or(Error::Unavailable)?;
        sqlx::query("INSERT INTO platform_iam.flare_staff_mfa_challenges(challenge_hash,csrf_hash,user_id,scope_tenant_id,credential_id,password_fingerprint,realm_host,attempt_key,created_at,expires_at)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)")
            .bind(fingerprint(&challenge)).bind(fingerprint(&csrf)).bind(subject).bind(tenant).bind(&c.id).bind(fingerprint(&hash))
            .bind(realm_host).bind(attempt_key).bind(now).bind(expires_at).execute(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        audit(&mut tx, subject, tenant, &c.id, "challenge").await?;
        still_valid(&mut tx, expires_at).await?;
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(LoginOutcome::Challenge(LoginChallenge {
            challenge,
            csrf,
            expires_at,
        }))
    }

    pub async fn complete_mfa_login(
        &self,
        challenge: &str,
        csrf: &str,
        realm_host: &str,
        code: &str,
    ) -> Result<IssuedSession> {
        if !crate::domain::aggregate::staff_session::canonical_csrf_nonce(challenge)
            || !crate::domain::aggregate::staff_session::canonical_csrf_nonce(csrf)
            || code.len() > 128
        {
            return Err(Error::Unauthorized);
        }
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let hash = fingerprint(challenge);
        let subject: String = sqlx::query_scalar(
            "SELECT user_id FROM platform_iam.flare_staff_mfa_challenges WHERE challenge_hash=$1",
        )
        .bind(&hash)
        .fetch_optional(&mut **fence.transaction())
        .await
        .map_err(|_| Error::Unavailable)?
        .ok_or(Error::Unauthorized)?;
        let (home, password_hash) = lock_employee(fence.transaction(), &subject).await?;
        let row=sqlx::query("SELECT * FROM platform_iam.flare_staff_mfa_challenges WHERE challenge_hash=$1 FOR UPDATE")
            .bind(&hash).fetch_one(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?;
        let tenant: Option<String> = row.get("scope_tenant_id");
        let authority =
            current(fence.transaction(), &self.host, &subject, tenant.as_deref()).await?;
        let now = authority.now_ms;
        let c = credential(fence.transaction(), &subject)
            .await?
            .filter(|c| c.enabled.is_some())
            .ok_or(Error::Unauthorized)?;
        use subtle::ConstantTimeEq;
        if home != tenant
            || row.get::<String, _>("realm_host") != realm_host
            || row.get::<String, _>("credential_id") != c.id
            || row.get::<Option<i64>, _>("consumed_at").is_some()
            || row.get::<i16, _>("attempts") >= 5
            || now < row.get::<i64, _>("created_at")
            || now >= row.get::<i64, _>("expires_at")
            || !bool::from(
                row.get::<String, _>("csrf_hash")
                    .as_bytes()
                    .ct_eq(fingerprint(csrf).as_bytes()),
            )
            || !bool::from(
                row.get::<String, _>("password_fingerprint")
                    .as_bytes()
                    .ct_eq(fingerprint(&password_hash).as_bytes()),
            )
        {
            return Err(Error::Unauthorized);
        }
        let accepted =
            verify_factor(self, fence.transaction(), &subject, &c, code, now, true).await?;
        sqlx::query(
            "UPDATE platform_iam.flare_staff_mfa_challenges SET attempts=attempts+1,
            consumed_at=CASE WHEN $2 OR attempts>=4 THEN $3 ELSE NULL END WHERE challenge_hash=$1",
        )
        .bind(&hash)
        .bind(accepted)
        .bind(now)
        .execute(&mut **fence.transaction())
        .await
        .map_err(|_| Error::Unavailable)?;
        audit(
            fence.transaction(),
            &subject,
            tenant.as_deref(),
            &c.id,
            if accepted {
                "login_verified"
            } else {
                "login_rejected"
            },
        )
        .await?;
        if !accepted {
            tx.commit().await.map_err(|_| Error::Unavailable)?;
            return Err(Error::Unauthorized);
        }
        fence.prepare(&self.host, &self.keys, false).await?;
        let authority = current(&mut tx, &self.host, &subject, tenant.as_deref()).await?;
        let issued = self
            .issue_login_in_tx(
                &mut tx,
                &subject,
                authority,
                &row.get::<String, _>("attempt_key"),
                Some((&c.id, now)),
            )
            .await?;
        still_valid(&mut tx, row.get("expires_at")).await?;
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(issued)
    }

    pub async fn mfa_status(
        &self,
        subject: &str,
        tenant: Option<&str>,
        sid: &str,
    ) -> Result<MfaStatus> {
        // A read: no row or publish locks, so it also runs on the SELECT-only query login.
        let mut tx = self.transaction().await?;
        let (now, _) = check_interactive(&mut tx, subject, tenant, sid, true).await?;
        let c: Option<(String, Option<i64>, Option<i64>, String)> = sqlx::query_as(
            "SELECT credential_id,enabled_at,enrollment_expires_at,authenticator
             FROM platform_iam.flare_staff_mfa_credentials WHERE user_id=$1",
        )
        .bind(subject)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| Error::Unavailable)?;
        let id = c.as_ref().map(|(id, ..)| id);
        let verified:Option<i64>=sqlx::query_scalar("SELECT mfa_verified_at FROM platform_iam.flare_auth_refresh_sessions WHERE sid=$1 AND mfa_credential_id=$2")
            .bind(sid).bind(id).fetch_optional(&mut *tx).await.map_err(|_|Error::Unavailable)?.flatten();
        let remaining: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM platform_iam.flare_staff_mfa_recovery WHERE credential_id=$1",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| Error::Unavailable)?;
        let enabled = c.as_ref().is_some_and(|(_, enabled, ..)| enabled.is_some());
        let authenticator = match c.as_ref() {
            Some((_, Some(_), _, app)) => Some(
                Authenticator::parse(app)
                    .map_err(|_| Error::Unavailable)?
                    .as_str(),
            ),
            _ => None,
        };
        let result = MfaStatus {
            configured: self.mfa_cipher.is_some(),
            enabled,
            authenticator,
            enrollment_expires_at: c
                .as_ref()
                .and_then(|(_, _, expires, _)| *expires)
                .filter(|at| *at > now),
            verified_until: verified
                .filter(|at| enabled && *at <= now)
                .and_then(|at| at.checked_add(MFA_FRESHNESS_MS))
                .filter(|at| *at > now),
            recovery_codes_remaining: remaining,
        };
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(result)
    }
    pub async fn begin_mfa_enrollment(
        &self,
        subject: &str,
        tenant: Option<&str>,
        sid: &str,
        password: &str,
        authenticator: Authenticator,
    ) -> Result<Enrollment> {
        if password.is_empty() || password.len() > 256 {
            return Err(Error::Unauthorized);
        }
        let cipher = self.mfa_cipher.as_ref().ok_or(Error::Unavailable)?;
        let mut tx = self.transaction().await?;
        RoleBundleTransaction::lock(&mut tx).await?;
        let (now, username) = lock_interactive(&mut tx, subject, tenant, sid, false).await?;
        let (_, hash) = lock_employee(&mut tx, subject).await?;
        if !reauthenticate(&mut tx, subject, password, &hash).await? {
            audit(
                &mut tx,
                subject,
                tenant,
                subject,
                "enrollment_password_rejected",
            )
            .await?;
            tx.commit().await.map_err(|_| Error::Unavailable)?;
            return Err(Error::Unauthorized);
        }
        if credential(&mut tx, subject)
            .await?
            .is_some_and(|c| c.enabled.is_some())
        {
            return Err(Error::Forbidden);
        }
        let id = uuid::Uuid::new_v4().to_string();
        let secret = TotpSecret::generate(authenticator).map_err(|_| Error::Unavailable)?;
        let uri = secret
            .provisioning_uri("Flare IM", &username)
            .map_err(|_| Error::Unavailable)?;
        let encrypted = cipher.seal(subject, &id, &secret)?;
        let expires_at = now.checked_add(CHALLENGE_MS).ok_or(Error::Unavailable)?;
        sqlx::query("INSERT INTO platform_iam.flare_staff_mfa_credentials(user_id,credential_id,secret_cipher,authenticator,enrollment_sid,enrollment_expires_at,last_observed_ms)
            VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(user_id) DO UPDATE SET credential_id=EXCLUDED.credential_id,secret_cipher=EXCLUDED.secret_cipher,authenticator=EXCLUDED.authenticator,
            enrollment_sid=EXCLUDED.enrollment_sid,enrollment_expires_at=EXCLUDED.enrollment_expires_at,failed_attempts=0,locked_until_ms=NULL,last_accepted_step=NULL,last_observed_ms=EXCLUDED.last_observed_ms")
            .bind(subject).bind(&id).bind(encrypted).bind(authenticator.as_str()).bind(sid).bind(expires_at).bind(now).execute(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        audit(&mut tx, subject, tenant, &id, "enrollment_started").await?;
        still_valid(&mut tx, expires_at).await?;
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(Enrollment { uri, expires_at })
    }
    pub async fn confirm_mfa_enrollment(
        &self,
        subject: &str,
        tenant: Option<&str>,
        sid: &str,
        code: &str,
    ) -> Result<RecoveryCodes> {
        if code.len() > 128 {
            return Err(Error::Unauthorized);
        }
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let (now, _) = lock_interactive(fence.transaction(), subject, tenant, sid, false).await?;
        let c = credential(fence.transaction(), subject)
            .await?
            .ok_or(Error::Unauthorized)?;
        if c.enabled.is_some()
            || c.enrollment_sid.as_deref() != Some(sid)
            || c.expires.is_none_or(|at| now >= at)
        {
            return Err(Error::Unauthorized);
        }
        let accepted =
            verify_factor(self, fence.transaction(), subject, &c, code, now, false).await?;
        audit(
            fence.transaction(),
            subject,
            tenant,
            &c.id,
            if accepted {
                "enrolled"
            } else {
                "enrollment_rejected"
            },
        )
        .await?;
        if !accepted {
            tx.commit().await.map_err(|_| Error::Unavailable)?;
            return Err(Error::Unauthorized);
        }
        sqlx::query("UPDATE platform_iam.flare_staff_mfa_credentials SET enabled_at=$2,enrollment_sid=NULL,enrollment_expires_at=NULL WHERE user_id=$1")
            .bind(subject).bind(now).execute(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?;
        sqlx::query("UPDATE platform_iam.flare_auth_refresh_sessions SET mfa_credential_id=$2,mfa_verified_at=$3 WHERE sid=$1")
            .bind(sid).bind(&c.id).bind(now).execute(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?;
        let mut codes = Zeroizing::new(Vec::new());
        for _ in 0..8 {
            let code = format!("{RECOVERY_PREFIX}{}", random_nonce());
            sqlx::query("INSERT INTO platform_iam.flare_staff_mfa_recovery(credential_id,code_hash) VALUES($1,$2)")
                .bind(&c.id).bind(fingerprint(&code)).execute(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?;
            codes.push(code);
        }
        revoke_others(fence.transaction(), subject, sid).await?;
        fence.prepare(&self.host, &self.keys, false).await?;
        still_valid(&mut tx, c.expires.ok_or(Error::Unauthorized)?).await?;
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(RecoveryCodes { codes })
    }
    pub async fn verify_mfa(
        &self,
        subject: &str,
        tenant: Option<&str>,
        sid: &str,
        code: &str,
    ) -> Result<()> {
        if code.len() > 128 {
            return Err(Error::Unauthorized);
        }
        let mut tx = self.transaction().await?;
        RoleBundleTransaction::lock(&mut tx).await?;
        let (now, _) = lock_interactive(&mut tx, subject, tenant, sid, true).await?;
        let c = credential(&mut tx, subject)
            .await?
            .filter(|c| c.enabled.is_some())
            .ok_or(Error::Unauthorized)?;
        let accepted = verify_factor(self, &mut tx, subject, &c, code, now, true).await?;
        if accepted {
            sqlx::query("UPDATE platform_iam.flare_auth_refresh_sessions SET mfa_credential_id=$2,mfa_verified_at=$3 WHERE sid=$1")
            .bind(sid).bind(&c.id).bind(now).execute(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        }
        audit(
            &mut tx,
            subject,
            tenant,
            &c.id,
            if accepted {
                "step_up"
            } else {
                "step_up_rejected"
            },
        )
        .await?;
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        if accepted {
            Ok(())
        } else {
            Err(Error::Unauthorized)
        }
    }
    pub async fn disable_mfa(
        &self,
        subject: &str,
        tenant: Option<&str>,
        sid: &str,
        password: &str,
        code: &str,
    ) -> Result<()> {
        if password.is_empty() || password.len() > 256 || code.len() > 128 {
            return Err(Error::Unauthorized);
        }
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let (now, _) = lock_interactive(fence.transaction(), subject, tenant, sid, false).await?;
        let (_, hash) = lock_employee(fence.transaction(), subject).await?;
        if !reauthenticate(fence.transaction(), subject, password, &hash).await? {
            audit(
                fence.transaction(),
                subject,
                tenant,
                subject,
                "disable_password_rejected",
            )
            .await?;
            tx.commit().await.map_err(|_| Error::Unavailable)?;
            return Err(Error::Unauthorized);
        }
        let c = credential(fence.transaction(), subject)
            .await?
            .filter(|c| c.enabled.is_some())
            .ok_or(Error::Unauthorized)?;
        let accepted =
            verify_factor(self, fence.transaction(), subject, &c, code, now, true).await?;
        audit(
            fence.transaction(),
            subject,
            tenant,
            &c.id,
            if accepted {
                "disabled"
            } else {
                "disable_rejected"
            },
        )
        .await?;
        if !accepted {
            tx.commit().await.map_err(|_| Error::Unavailable)?;
            return Err(Error::Unauthorized);
        }
        sqlx::query("DELETE FROM platform_iam.flare_staff_mfa_credentials WHERE user_id=$1")
            .bind(subject)
            .execute(&mut **fence.transaction())
            .await
            .map_err(|_| Error::Unavailable)?;
        sqlx::query("UPDATE platform_iam.flare_auth_refresh_sessions SET mfa_credential_id=NULL,mfa_verified_at=NULL WHERE user_id=$1")
            .bind(subject).execute(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?;
        revoke_others(fence.transaction(), subject, sid).await?;
        fence.prepare(&self.host, &self.keys, false).await?;
        tx.commit().await.map_err(|_| Error::Unavailable)
    }
}
