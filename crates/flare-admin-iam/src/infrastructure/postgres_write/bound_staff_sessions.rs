//! Normal staff-session UOW using persistent role bindings.
//! Sign AFTER the publisher/employee locks and fresh authoritative SQL snapshot.
//! Only a successful COMMIT releases access/refresh secrets to the caller.
use super::role_bundle::{IamKeys, ProjectionOutbox, RoleBundleTransaction};
use crate::application::handlers::command::crypto;
use crate::domain::aggregate::rbac::role_binding::BindingScope;
use crate::domain::aggregate::staff_authority::StaffAuthority;
use crate::domain::aggregate::staff_session::{
    AllResources, StaffAccessWindow, StaffResources, StaffSessionIdentity, StaffSessionSigner,
};
use crate::domain::fingerprint;
use crate::domain::ports::IamHost;
use crate::infrastructure::postgres_write::rbac::pg::role_bindings::{
    extended_authority, staff_authority,
};
use crate::{
    application::handlers::command::staff_sessions::random_nonce,
    domain::aggregate::refresh_lifetime::RefreshLifetime,
};
use flare_admin_kernel::{Error, Result};
use sqlx::{PgPool, Postgres, Row, Transaction};
use std::{collections::BTreeSet, sync::Arc};
pub mod break_glass;
pub mod command_assurance;
pub mod jit;
pub mod mfa;

/// No Debug/Serialize: credentials are returned only by this owning COMMIT path.
pub struct IssuedSession {
    jti: String,
    pub access: String,
    pub refresh: String,
    pub csrf: String,
    pub sid: String,
    pub identity: StaffSessionIdentity,
    pub permissions: BTreeSet<String>,
    pub access_expires_at_ms: i64,
    pub refresh_lifetime: RefreshLifetime,
}

struct SessionMaterial {
    sid: String,
    jti: String,
    csrf: String,
    refresh: String,
}
impl SessionMaterial {
    fn fresh(sid: String, csrf: String) -> Self {
        Self {
            sid,
            csrf,
            jti: uuid::Uuid::new_v4().to_string(),
            refresh: random_nonce(),
        }
    }
}

pub struct BoundStaffSessions {
    pool: PgPool,
    signer: Arc<StaffSessionSigner>,
    keys: IamKeys,
    outbox: Arc<dyn ProjectionOutbox>,
    mfa_cipher: Option<Arc<super::super::adapters::mfa_cipher_aes::MfaCipher>>,
    break_glass: break_glass::Policy,
    host: IamHost,
}
impl BoundStaffSessions {
    pub fn new(
        pool: PgPool,
        signer: Arc<StaffSessionSigner>,
        keys: IamKeys,
        outbox: Arc<dyn ProjectionOutbox>,
        host: IamHost,
    ) -> Self {
        Self {
            host,
            pool,
            signer,
            keys,
            outbox,
            mfa_cipher: None,
            break_glass: Default::default(),
        }
    }

    pub fn with_mfa_cipher(
        mut self,
        cipher: Option<Arc<super::super::adapters::mfa_cipher_aes::MfaCipher>>,
    ) -> Self {
        self.mfa_cipher = cipher;
        self
    }

    pub fn with_break_glass(mut self, policy: break_glass::Policy) -> Self {
        self.break_glass = policy;
        self
    }

    async fn transaction(&self) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.pool.begin().await.map_err(|_| Error::Unavailable)?;
        // Owned only; strict inherited caps win. No borrowed caller GUC mutation.
        sqlx::query("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
            .execute(&mut *tx)
            .await
            .map_err(|_| Error::Unavailable)?;
        let configured = sqlx::query("SELECT pg_catalog.set_config('lock_timeout',
            (CASE WHEN l.setting::bigint=0 THEN 2000 ELSE LEAST(l.setting::bigint,2000) END)::text || 'ms',true),
            pg_catalog.set_config('statement_timeout',
            (CASE WHEN s.setting::bigint=0 THEN 5000 ELSE LEAST(s.setting::bigint,5000) END)::text || 'ms',true)
            FROM pg_catalog.pg_settings l CROSS JOIN pg_catalog.pg_settings s
            WHERE l.name='lock_timeout' AND s.name='statement_timeout' AND l.unit='ms' AND s.unit='ms'")
            .fetch_optional(&mut *tx).await.map_err(|_| Error::Unavailable)?;
        if configured.is_none() {
            return Err(Error::Unavailable);
        }
        Ok(tx)
    }

    pub async fn login(
        &self,
        subject: &str,
        expected_tenant: Option<&str>,
        password: &str,
        attempt_key: &str,
    ) -> Result<IssuedSession> {
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let (home, hash) = lock_employee(fence.transaction(), subject).await?;
        if home.as_deref() != expected_tenant || !crypto::verify_password(password, &hash).await {
            return Err(Error::Unauthorized);
        }
        // All password-only callers fail closed once the second factor is enabled.
        if mfa::enabled_in_tx(fence.transaction(), subject).await? {
            return Err(Error::Unauthorized);
        }
        fence
            .prepare_persisted(&self.keys, self.outbox.as_ref(), false)
            .await?;
        let authority = current(&mut tx, &self.host, subject, home.as_deref()).await?;
        let issued = self
            .issue_login_in_tx(&mut tx, subject, authority, attempt_key, None)
            .await?;
        still_valid(&mut tx, issued.access_expires_at_ms).await?;
        // Unknown COMMIT does not release any token; no POST retry or invented acknowledgement.
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(issued)
    }

    async fn issue_login_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        subject: &str,
        authority: StaffAuthority,
        attempt_key: &str,
        mfa: Option<(&str, i64)>,
    ) -> Result<IssuedSession> {
        // A designation never grants authority or bypasses MFA. Both password
        // and completed MFA login converge here, under the normal IAM fence.
        let emergency = self.break_glass.contains(subject);
        let now = authority.now_ms;
        let lifetime = RefreshLifetime::start(now).map_err(|_| Error::Unauthorized)?;
        let issued = self.sign(
            subject,
            authority,
            lifetime,
            SessionMaterial::fresh(uuid::Uuid::new_v4().to_string(), random_nonce()),
        )?;
        sqlx::query("INSERT INTO platform_iam.flare_auth_refresh_sessions
            (sid,user_id,refresh_hash,csrf_nonce,access_jti,access_expires_at,generation,created_at,last_rotated_at,scope_tenant_id,mfa_credential_id,mfa_verified_at)
            VALUES($1,$2,$3,$4,$5,$6,0,$7,$7,$8,$9,$10)")
            .bind(&issued.sid).bind(subject).bind(fingerprint(&issued.refresh)).bind(&issued.csrf)
            .bind(&issued.jti).bind(issued.access_expires_at_ms).bind(now).bind(&issued.identity.tenant_id)
            .bind(mfa.map(|v|v.0)).bind(mfa.map(|v|v.1)).execute(&mut **tx).await.map_err(|_|Error::Unavailable)?;
        sqlx::query("DELETE FROM platform_iam.flare_login_attempts WHERE key=$1")
            .bind(attempt_key)
            .execute(&mut **tx)
            .await
            .map_err(|_| Error::Unavailable)?;
        flare_admin_audit::api::transaction::identity_effect(
            tx,
            subject,
            issued.identity.tenant_id.as_deref(),
            &issued.sid,
            "login",
        )
        .await?;
        if emergency {
            flare_admin_audit::api::transaction::break_glass_login(tx, subject, &issued.sid)
                .await?;
        }
        still_valid(tx, issued.access_expires_at_ms).await?;
        Ok(issued)
    }

    /// Caller already verified Origin and CSRF against the refresh-family nonce.
    /// Re-check that nonce and original realm in the locked current family here.
    pub async fn rotate(
        &self,
        refresh: &str,
        csrf: &str,
        expected_tenant: Option<&str>,
    ) -> Result<IssuedSession> {
        let hash = fingerprint(refresh);
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let subject: String = sqlx::query_scalar(
            "SELECT user_id FROM platform_iam.flare_auth_refresh_sessions
            WHERE refresh_hash=$1 AND revoked_at IS NULL",
        )
        .bind(&hash)
        .fetch_optional(&mut **fence.transaction())
        .await
        .map_err(|_| Error::Unavailable)?
        .ok_or(Error::Unauthorized)?;
        let (home, _) = lock_employee(fence.transaction(), &subject).await?;
        if home.as_deref() != expected_tenant {
            return Err(Error::Unauthorized);
        }
        let row = sqlx::query(
            "SELECT sid,csrf_nonce,generation,created_at,last_rotated_at,scope_tenant_id,
            access_jti,access_expires_at,revoked_at FROM platform_iam.flare_auth_refresh_sessions
            WHERE refresh_hash=$1 AND user_id=$2 AND revoked_at IS NULL FOR UPDATE",
        )
        .bind(&hash)
        .bind(&subject)
        .fetch_optional(&mut **fence.transaction())
        .await
        .map_err(|_| Error::Unavailable)?
        .ok_or(Error::Unauthorized)?;
        if row.get::<String, _>("csrf_nonce") != csrf
            || row.get::<Option<String>, _>("scope_tenant_id").as_deref() != expected_tenant
        {
            return Err(Error::Unauthorized);
        }
        // Refresh preserves the original MFA timestamp. It never creates assurance.
        mfa::require_assured_in_tx(
            fence.transaction(),
            &subject,
            expected_tenant,
            &row.get::<String, _>("sid"),
        )
        .await?;
        let now: i64 = sqlx::query_scalar("SELECT public.ms_now()")
            .fetch_one(&mut **fence.transaction())
            .await
            .map_err(|_| Error::Unavailable)?;
        let generation =
            u64::try_from(row.get::<i64, _>("generation")).map_err(|_| Error::Unauthorized)?;
        let old = RefreshLifetime::restore(
            row.get("created_at"),
            row.get("last_rotated_at"),
            generation,
            row.get("revoked_at"),
        )
        .map_err(|_| Error::Unauthorized)?;
        let next = old
            .plan_rotation(generation, now)
            .map_err(|_| Error::Unauthorized)?
            .next_state();
        sqlx::query(
            "INSERT INTO platform_iam.flare_auth_session_revocations(jti,expires_at)
            SELECT $1,$2 WHERE $2>$3 ON CONFLICT DO NOTHING",
        )
        .bind(row.get::<String, _>("access_jti"))
        .bind(row.get::<i64, _>("access_expires_at"))
        .bind(now)
        .execute(&mut **fence.transaction())
        .await
        .map_err(|_| Error::Unavailable)?;
        fence
            .prepare_persisted(&self.keys, self.outbox.as_ref(), false)
            .await?;
        let authority = current(&mut tx, &self.host, &subject, home.as_deref()).await?;
        let issued = self.sign(
            &subject,
            authority,
            next,
            SessionMaterial::fresh(row.get("sid"), csrf.to_string()),
        )?;
        let changed = sqlx::query(
            "UPDATE platform_iam.flare_auth_refresh_sessions SET refresh_hash=$3,
            access_jti=$4,access_expires_at=$5,generation=$6,last_rotated_at=$7
            WHERE sid=$1 AND refresh_hash=$2 AND generation=$8 AND revoked_at IS NULL",
        )
        .bind(&issued.sid)
        .bind(&hash)
        .bind(fingerprint(&issued.refresh))
        .bind(&issued.jti)
        .bind(issued.access_expires_at_ms)
        .bind(i64::try_from(next.generation()).map_err(|_| Error::Unauthorized)?)
        .bind(now)
        .bind(i64::try_from(generation).map_err(|_| Error::Unauthorized)?)
        .execute(&mut *tx)
        .await
        .map_err(|_| Error::Unavailable)?
        .rows_affected();
        if changed != 1 {
            return Err(Error::Unauthorized);
        }
        still_valid(&mut tx, issued.access_expires_at_ms).await?;
        still_valid(&mut tx, old.expires_at_ms()).await?;
        flare_admin_audit::api::transaction::identity_effect(
            &mut tx,
            &subject,
            expected_tenant,
            &issued.sid,
            "refresh",
        )
        .await?;
        still_valid(&mut tx, issued.access_expires_at_ms).await?;
        still_valid(&mut tx, old.expires_at_ms()).await?;
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(issued)
    }

    /// Family revocation and its delivery intent commit together; no best-effort publication.
    pub async fn logout(&self, subject: &str, sid: &str) -> Result<()> {
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        // Employee first matches login/rotation/password order.
        sqlx::query("SELECT id FROM platform_iam.flare_iam_employees WHERE id=$1 FOR UPDATE")
            .bind(subject)
            .execute(&mut **fence.transaction())
            .await
            .map_err(|_| Error::Unavailable)?;
        let changed: i64 = sqlx::query_scalar("WITH ended AS (
            UPDATE platform_iam.flare_auth_refresh_sessions SET revoked_at=public.ms_now()
            WHERE sid=$1 AND user_id=$2 AND revoked_at IS NULL RETURNING access_jti,access_expires_at)
            , tombstones AS (
            INSERT INTO platform_iam.flare_auth_session_revocations(jti,expires_at)
            SELECT access_jti,access_expires_at FROM ended WHERE access_expires_at>public.ms_now()
            ON CONFLICT DO NOTHING RETURNING jti) SELECT count(*) FROM ended")
            .bind(sid).bind(subject).fetch_one(&mut **fence.transaction()).await.map_err(|_| Error::Unavailable)?;
        fence
            .prepare_persisted(&self.keys, self.outbox.as_ref(), false)
            .await?;
        if changed > 0 {
            let tenant: Option<String> = sqlx::query_scalar(
                "SELECT tenant_id FROM platform_iam.flare_iam_employees WHERE id=$1",
            )
            .bind(subject)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| Error::Unavailable)?;
            flare_admin_audit::api::transaction::identity_effect(
                &mut tx,
                subject,
                tenant.as_deref(),
                sid,
                "logout",
            )
            .await?;
        }
        tx.commit().await.map_err(|_| Error::Unavailable)
    }

    pub async fn update_profile(
        &self,
        actor: &crate::domain::Actor,
        input: crate::domain::Profile,
    ) -> Result<()> {
        self.update_profile_in_session(actor, input, None).await
    }
    pub async fn update_profile_in_session(
        &self,
        actor: &crate::domain::Actor,
        input: crate::domain::Profile,
        sid: Option<&str>,
    ) -> Result<()> {
        input.validate()?;
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let (home, old_hash) = lock_employee(fence.transaction(), &actor.id).await?;
        if home != actor.tenant_id {
            return Err(Error::Unauthorized);
        }
        current(fence.transaction(), &self.host, &actor.id, home.as_deref()).await?;
        let old_email: Option<String> =
            sqlx::query_scalar("SELECT email FROM platform_iam.flare_iam_employees WHERE id=$1")
                .bind(&actor.id)
                .fetch_one(&mut **fence.transaction())
                .await
                .map_err(|_| Error::Unavailable)?;
        let email_changed = input
            .email
            .as_ref()
            .is_some_and(|email| Some(email) != old_email.as_ref());
        if email_changed {
            let sid = sid.ok_or(Error::Forbidden)?;
            mfa::lock_interactive(fence.transaction(), &actor.id, home.as_deref(), sid, true)
                .await?;
            mfa::require_fresh_in_tx(fence.transaction(), &actor.id, home.as_deref(), sid).await?;
            if !mfa::reauthenticate(
                fence.transaction(),
                &actor.id,
                input.current_password.as_deref().unwrap_or(""),
                &old_hash,
            )
            .await?
            {
                flare_admin_audit::api::transaction::staff_mail_effect(
                    fence.transaction(),
                    &actor.id,
                    home.as_deref(),
                    &actor.id,
                    "email_password_rejected",
                )
                .await?;
                tx.commit().await.map_err(|_| Error::Unavailable)?;
                return Err(Error::Forbidden);
            }
        }
        let new_hash = match input.password.filter(|p| !p.is_empty()) {
            Some(password) => {
                mfa::require_fresh_in_tx(
                    fence.transaction(),
                    &actor.id,
                    actor.tenant_id.as_deref(),
                    sid.unwrap_or(""),
                )
                .await?;
                if !email_changed
                    && !crypto::verify_password(
                        input.current_password.as_deref().unwrap_or(""),
                        &old_hash,
                    )
                    .await
                {
                    return Err(Error::bad("当前密码不正确"));
                }
                Some(
                    crypto::hash_password(&password)
                        .await
                        .map_err(|_| Error::Unavailable)?,
                )
            }
            None => None,
        };
        sqlx::query("UPDATE platform_iam.flare_iam_employees SET display_name=$2,
            avatar=COALESCE($3,avatar),phone=COALESCE($4,phone),email=COALESCE($5,email),
            password_hash=COALESCE($6,password_hash),attrs=CASE WHEN $6::text IS NULL THEN attrs ELSE attrs-'must_change_password' END
            WHERE id=$1")
            .bind(&actor.id).bind(input.display_name).bind(input.avatar).bind(input.phone).bind(input.email).bind(&new_hash)
            .execute(&mut **fence.transaction()).await.map_err(|_| Error::Unavailable)?;
        if email_changed {
            sqlx::query("UPDATE platform_iam.staff_mail_tokens SET consumed_at=COALESCE(consumed_at,public.ms_now()) WHERE subject_id=$1").bind(&actor.id).execute(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?;
            sqlx::query("UPDATE platform_iam.staff_mail_outbox SET status='cancelled',payload=NULL,lease_id=NULL,lease_until=NULL WHERE subject_id=$1 AND status='pending'").bind(&actor.id).execute(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?;
        }
        if new_hash.is_some() {
            sqlx::query(
                "INSERT INTO platform_iam.flare_auth_session_revocations(jti,expires_at)
                SELECT access_jti,access_expires_at FROM platform_iam.flare_auth_refresh_sessions
                WHERE user_id=$1 AND access_expires_at>public.ms_now() ON CONFLICT DO NOTHING",
            )
            .bind(&actor.id)
            .execute(&mut **fence.transaction())
            .await
            .map_err(|_| Error::Unavailable)?;
            sqlx::query("UPDATE platform_iam.flare_auth_refresh_sessions SET revoked_at=COALESCE(revoked_at,public.ms_now()) WHERE user_id=$1")
                .bind(&actor.id).execute(&mut **fence.transaction()).await.map_err(|_| Error::Unavailable)?;
            sqlx::query("UPDATE platform_iam.flare_auth_personal_tokens SET revoked_at=COALESCE(revoked_at,public.ms_now()) WHERE user_id=$1")
                .bind(&actor.id).execute(&mut **fence.transaction()).await.map_err(|_| Error::Unavailable)?;
            fence
                .prepare_persisted(&self.keys, self.outbox.as_ref(), false)
                .await?;
        }
        flare_admin_audit::api::transaction::record(
            &mut flare_admin_kernel::InTx::of(&mut tx),
            &actor.id,
            home.as_deref(),
            None,
            "employee",
            &actor.id,
            if new_hash.is_some() {
                "change_password"
            } else {
                "update_profile"
            },
        )
        .await?;
        tx.commit().await.map_err(|_| Error::Unavailable)
    }

    fn sign(
        &self,
        subject: &str,
        authority: StaffAuthority,
        lifetime: RefreshLifetime,
        material: SessionMaterial,
    ) -> Result<IssuedSession> {
        if self.break_glass.contains(subject)
            && (authority.tenant_id.is_some() || !authority.builtin_keys.contains("platform_admin"))
        {
            return Err(Error::Unauthorized);
        }
        let SessionMaterial {
            sid,
            jti,
            csrf,
            refresh,
        } = material;
        if authority.role_ids.is_empty() && !authority.must_change_password {
            return Err(Error::Unauthorized);
        }
        let window = access_window(
            &authority,
            &lifetime,
            flare_admin_kernel::time_ms::unix_millis_now(),
        )?;
        let (roles, resources, permissions) = if authority.must_change_password {
            (
                Vec::new(),
                StaffResources::List(Vec::new()),
                BTreeSet::new(),
            )
        } else {
            let resources = if authority.tenant_id.is_none() {
                StaffResources::All(AllResources::All)
            } else {
                StaffResources::List(authority.resource_ids)
            };
            (authority.role_ids, resources, authority.permissions)
        };
        let identity = StaffSessionIdentity {
            sub: subject.into(),
            tenant_id: authority.tenant_id,
            roles,
            resources,
            perm_v: u64::try_from(authority.permission_version).map_err(|_| Error::Unavailable)?,
            must_change_password: authority.must_change_password,
        };
        let access = self
            .signer
            .issue_in_window(identity.clone(), &sid, &jti, &csrf, window)
            .map_err(|_| Error::Unavailable)?;
        Ok(IssuedSession {
            jti,
            access,
            refresh,
            csrf,
            sid,
            identity,
            permissions,
            access_expires_at_ms: i64::try_from(window.expires_at())
                .ok()
                .and_then(|v| v.checked_mul(1000))
                .ok_or(Error::Unavailable)?,
            refresh_lifetime: lifetime,
        })
    }
}

fn access_window(
    authority: &StaffAuthority,
    lifetime: &RefreshLifetime,
    access_now_ms: i64,
) -> Result<StaffAccessWindow> {
    // The access signer and HTTP/Gateway verifiers use the application wall clock.
    // A database clock slightly ahead must not create a future iat after COMMIT.
    // SQL remains authoritative for permissions, binding expiry and refresh lifetime.
    let now = u64::try_from(access_now_ms / 1000).map_err(|_| Error::Unavailable)?;
    let snapshot_deadline = u64::try_from(authority.now_ms / 1000)
        .ok()
        .and_then(|at| {
            at.checked_add(crate::domain::aggregate::staff_session::STAFF_ACCESS_TTL_SECONDS)
        })
        .ok_or(Error::Unavailable)?;
    let binding_deadline = if authority.must_change_password {
        None
    } else {
        authority
            .earliest_expiry_ms
            .map(|ms| u64::try_from(ms / 1000))
            .transpose()
            .map_err(|_| Error::Unavailable)?
    };
    let family_deadline =
        u64::try_from(lifetime.expires_at_ms() / 1000).map_err(|_| Error::Unavailable)?;
    let deadline = Some(
        binding_deadline
            .map_or(family_deadline, |at| at.min(family_deadline))
            .min(snapshot_deadline),
    );
    StaffAccessWindow::new(now, deadline).map_err(|_| Error::Unauthorized)
}

async fn lock_employee(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
) -> Result<(Option<String>, String)> {
    sqlx::query_as(
        "SELECT tenant_id,password_hash FROM platform_iam.flare_iam_employees
        WHERE id=$1 AND is_active FOR UPDATE",
    )
    .bind(subject)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| Error::Unavailable)?
    .ok_or(Error::Unauthorized)
}
/// The home-scope authority with catalog codes only, for checks that issue nothing.
async fn current_codes(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    home: Option<&str>,
) -> Result<StaffAuthority> {
    staff_authority(tx, subject, &home_scope(home)?).await
}

fn home_scope(home: Option<&str>) -> Result<BindingScope> {
    Ok(home
        .map(BindingScope::tenant)
        .transpose()
        .map_err(|_| Error::Unauthorized)?
        .unwrap_or(BindingScope::Platform))
}

/// The home-scope authority a session or delegation is issued from.
async fn current(
    tx: &mut Transaction<'_, Postgres>,
    host: &IamHost,
    subject: &str,
    home: Option<&str>,
) -> Result<StaffAuthority> {
    extended_authority(tx, host, subject, &home_scope(home)?).await
}

async fn still_valid(tx: &mut Transaction<'_, Postgres>, expires_at: i64) -> Result<()> {
    let valid: bool = sqlx::query_scalar("SELECT public.ms_now()<$1")
        .bind(expires_at)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| Error::Unavailable)?;
    if valid {
        Ok(())
    } else {
        Err(Error::Unauthorized)
    }
}

#[cfg(test)]
mod access_clock_tests {
    use super::*;
    use crate::domain::aggregate::staff_session::StaffSessionVerifier;
    use ed25519_dalek::{SigningKey, pkcs8::EncodePrivateKey};

    const NOW: i64 = 1_800_000_000_000;
    fn authority(database_now_ms: i64) -> StaffAuthority {
        StaffAuthority {
            username: "staff".into(),
            tenant_id: Some("101".into()),
            resource_ids: vec!["201".into()],
            now_ms: database_now_ms,
            role_ids: vec!["role-1".into()],
            permissions: BTreeSet::new(),
            builtin_keys: BTreeSet::new(),
            earliest_expiry_ms: None,
            permission_version: 1,
            must_change_password: false,
        }
    }
    fn verify_window(window: StaffAccessWindow, host_now_ms: i64) {
        let key = SigningKey::from_bytes(&[19; 32]);
        let signer = StaffSessionSigner::from_ed25519_pem(
            "iam-1",
            key.to_pkcs8_pem(Default::default()).unwrap().as_bytes(),
        )
        .unwrap();
        let keys = IamKeys::ed25519("iam-1", &key.verifying_key().to_bytes());
        let token = signer
            .issue_in_window(
                StaffSessionIdentity {
                    sub: "staff-1".into(),
                    tenant_id: Some("101".into()),
                    roles: vec!["role-1".into()],
                    resources: StaffResources::List(vec!["201".into()]),
                    perm_v: 1,
                    must_change_password: false,
                },
                &uuid::Uuid::new_v4().to_string(),
                &uuid::Uuid::new_v4().to_string(),
                &random_nonce(),
                window,
            )
            .unwrap();
        let verifier = StaffSessionVerifier::from_jwks(&keys.jwks).unwrap();
        assert!(
            verifier
                .verify_at(&token, (host_now_ms / 1000) as u64)
                .is_ok(),
            "a just-issued token must be usable by the strict HTTP/Gateway verifier"
        );
    }
    #[test]
    fn database_ahead_across_second_does_not_issue_future_access() {
        let lifetime = RefreshLifetime::start(NOW + 1450).unwrap();
        let window = access_window(&authority(NOW + 1450), &lifetime, NOW + 900).unwrap();
        verify_window(window, NOW + 900);
        assert_eq!(window.issued_at(), (NOW / 1000) as u64);
        assert_eq!(window.expires_at(), (NOW / 1000 + 900) as u64);
    }
    #[test]
    fn database_behind_cannot_extend_snapshot_access_budget() {
        let lifetime = RefreshLifetime::start(NOW + 400).unwrap();
        let window = access_window(&authority(NOW + 400), &lifetime, NOW + 1000).unwrap();
        verify_window(window, NOW + 1000);
        assert_eq!(window.issued_at(), (NOW / 1000 + 1) as u64);
        assert_eq!(window.expires_at(), (NOW / 1000 + 900) as u64);
    }
    #[test]
    fn neither_clock_can_extend_a_role_or_refresh_deadline() {
        let lifetime = RefreshLifetime::start(NOW).unwrap();
        let mut auth = authority(NOW + 1450);
        auth.earliest_expiry_ms = Some(NOW + 2999);
        let window = access_window(&auth, &lifetime, NOW + 900).unwrap();
        assert_eq!(window.expires_at(), (NOW / 1000 + 2) as u64);
        assert!(access_window(&auth, &lifetime, NOW + 2000).is_err());
        auth.earliest_expiry_ms = None;
        assert!(access_window(&auth, &lifetime, lifetime.expires_at_ms()).is_err());
    }
}
