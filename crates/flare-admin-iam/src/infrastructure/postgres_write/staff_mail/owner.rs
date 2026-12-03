use super::*;
use crate::{
    application::handlers::command::staff_sessions::random_nonce,
    domain::aggregate::rbac::role_binding::BindingScope,
    domain::{Actor, LoginPolicy, fingerprint},
    infrastructure::{
        postgres_write::bound_staff_sessions::mfa,
        postgres_write::role_bundle::RoleBundleTransaction, postgres_write::staff_management,
    },
};
use sqlx::{Postgres, Row, Transaction};

pub(super) async fn transaction(pool: &PgPool) -> Result<Transaction<'static, Postgres>> {
    let mut tx = pool.begin().await.map_err(|_| Error::Unavailable)?;
    let configured=sqlx::query("SELECT pg_catalog.set_config('lock_timeout',
      (CASE WHEN l.setting::bigint=0 THEN 2000 ELSE LEAST(l.setting::bigint,2000) END)::text||'ms',true),
      pg_catalog.set_config('statement_timeout',
      (CASE WHEN s.setting::bigint=0 THEN 5000 ELSE LEAST(s.setting::bigint,5000) END)::text||'ms',true)
      FROM pg_catalog.pg_settings l CROSS JOIN pg_catalog.pg_settings s
      WHERE l.name='lock_timeout' AND s.name='statement_timeout' AND l.unit='ms' AND s.unit='ms'")
        .fetch_optional(&mut *tx).await.map_err(|_|Error::Unavailable)?;
    if configured.is_none() {
        return Err(Error::Unavailable);
    }
    Ok(tx)
}
async fn quota(tx: &mut Transaction<'_, Postgres>, key: &str, limit: i32) -> Result<bool> {
    let attempts:i32=sqlx::query_scalar("INSERT INTO platform_iam.staff_mail_quotas(key,window_start,attempts) VALUES($1,public.ms_now(),1)
      ON CONFLICT(key) DO UPDATE SET window_start=CASE WHEN staff_mail_quotas.window_start<=public.ms_now()-3600000 THEN public.ms_now() ELSE staff_mail_quotas.window_start END,
      attempts=CASE WHEN staff_mail_quotas.window_start<=public.ms_now()-3600000 THEN 1 ELSE LEAST(staff_mail_quotas.attempts+1,100000) END RETURNING attempts")
        .bind(fingerprint(key)).fetch_one(&mut **tx).await.map_err(|_|Error::Unavailable)?;
    sqlx::query("DELETE FROM platform_iam.staff_mail_quotas WHERE key IN (SELECT key FROM platform_iam.staff_mail_quotas WHERE window_start<public.ms_now()-86400000 LIMIT 128)")
        .execute(&mut **tx).await.map_err(|_|Error::Unavailable)?;
    Ok(attempts <= limit)
}
fn allowed(policy: &LoginPolicy, tenant: Option<&str>) -> bool {
    tenant == policy.tenant_id.as_deref() || (policy.allow_platform && tenant.is_none())
}
async fn audit(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    id: &str,
    action: &str,
) -> Result<()> {
    flare_admin_audit::api::transaction::staff_mail_effect(tx, subject, tenant, id, action).await
}
impl StaffMail {
    /// Same outcome for unknown, disabled, unverified-email and rate-limited accounts.
    /// caller supplies only the trusted resolved LoginPolicy and observed client source.
    pub async fn request_reset(
        &self,
        policy: &LoginPolicy,
        realm: &str,
        client: &str,
        username: &str,
        email: &str,
    ) -> Result<()> {
        flare_admin_kernel::required(username, "username", 128)?;
        if email.len() > 254 || email.is_empty() || client.len() > 128 {
            return Err(Error::bad("invalid recovery input"));
        }
        self.config.link(realm, "validation")?;
        let mut tx = transaction(&self.pool).await?;
        if !quota(&mut tx, &format!("source/{realm}/{client}"), 20).await? {
            tx.commit().await.map_err(|_| Error::Unavailable)?;
            return Ok(());
        }
        let rows:Vec<(String,Option<String>)>=sqlx::query_as("SELECT id,tenant_id FROM platform_iam.flare_iam_employees WHERE username=$1 AND email=$2 AND is_active AND (tenant_id IS NOT DISTINCT FROM $3 OR ($4 AND tenant_id IS NULL)) LIMIT 2")
            .bind(username.trim()).bind(email.trim()).bind(&policy.tenant_id).bind(policy.allow_platform).fetch_all(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        if rows.len() != 1 {
            tx.commit().await.map_err(|_| Error::Unavailable)?;
            return Ok(());
        }
        let (subject, tenant) = &rows[0];
        if !allowed(policy, tenant.as_deref())
            || !quota(&mut tx, &format!("account/{subject}"), 3).await?
        {
            tx.commit().await.map_err(|_| Error::Unavailable)?;
            return Ok(());
        }
        // Quotas commit before the publisher fence: invitation takes publisher
        // before account quota, so never hold the reverse lock order here.
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        let mut tx = transaction(&self.pool).await?;
        RoleBundleTransaction::lock(&mut tx).await?;
        match self
            .queue(
                &mut tx,
                subject,
                tenant.as_deref(),
                realm,
                "reset",
                Some(email.trim()),
            )
            .await
        {
            Ok(()) => {}
            Err(
                Error::Unauthorized | Error::Forbidden | Error::NotFound | Error::Validation(_),
            ) => return Ok(()),
            Err(error) => return Err(error),
        }
        tx.commit().await.map_err(|_| Error::Unavailable)
    }
    pub async fn invite(
        &self,
        actor: &Actor,
        sid: &str,
        target: &BindingScope,
        subject: &str,
        policy: &LoginPolicy,
        realm: &str,
    ) -> Result<()> {
        let mut tx = transaction(&self.pool).await?;
        RoleBundleTransaction::lock(&mut tx).await?;
        mfa::lock_interactive(&mut tx, &actor.id, actor.tenant_id.as_deref(), sid, false).await?;
        mfa::require_fresh_in_tx(&mut tx, &actor.id, actor.tenant_id.as_deref(), sid).await?;
        let auth =
            staff_management::authorize(&mut tx, actor, target, "admin:rbac:employees:password")
                .await?;
        let tenant = (target.kind() == "tenant").then_some(target.id());
        if !allowed(policy, tenant) {
            return Err(Error::Forbidden);
        }
        // Target lock precedes its authority query just as the normal password writer.
        let found:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.flare_iam_employees WHERE id=$1 AND tenant_id IS NOT DISTINCT FROM $2)")
            .bind(subject).bind(tenant).fetch_one(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        if !found {
            return Err(Error::NotFound);
        }
        sqlx::query("SELECT id FROM platform_iam.flare_iam_employees WHERE id=$1 FOR UPDATE")
            .bind(subject)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| Error::Unavailable)?;
        staff_management::manageable_subject(&mut tx, &auth, target, subject).await?;
        if !quota(&mut tx, &format!("account/{subject}"), 3).await? {
            return Err(Error::Forbidden);
        }
        self.queue(&mut tx, subject, tenant, realm, "invite", None)
            .await?;
        tx.commit().await.map_err(|_| Error::Unavailable)
    }
    async fn queue(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        subject: &str,
        tenant: Option<&str>,
        realm: &str,
        purpose: &str,
        email: Option<&str>,
    ) -> Result<()> {
        let e=sqlx::query("SELECT password_hash,email,attrs,is_active FROM platform_iam.flare_iam_employees WHERE id=$1 AND tenant_id IS NOT DISTINCT FROM $2 FOR UPDATE")
            .bind(subject).bind(tenant).fetch_optional(&mut **tx).await.map_err(|_|Error::Unavailable)?.ok_or(Error::Unauthorized)?;
        let stored: String = e.try_get("email").map_err(|_| Error::Forbidden)?;
        if !e.get::<bool, _>("is_active")
            || email.is_some_and(|email| email != stored)
            || (purpose == "invite"
                && e.get::<serde_json::Value, _>("attrs")["must_change_password"] != true)
        {
            return Err(Error::Forbidden);
        }
        stored
            .parse::<lettre::message::Mailbox>()
            .map_err(|_| Error::bad("employee email is invalid"))?;
        if let Some(tenant) = tenant {
            let active: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM platform_catalog_read.tenants WHERE id=$1 AND is_active)",
            )
            .bind(tenant)
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| Error::Unavailable)?;
            if !active {
                return Err(Error::Forbidden);
            }
        }
        let id = uuid::Uuid::new_v4().to_string();
        let token = Zeroizing::new(format!("staff_mail_{}", random_nonce()));
        let link = self.config.link(realm, &token)?;
        // Zeroize serialized secret immediately after encryption; no plaintext SQL/log.
        #[derive(serde::Serialize)]
        struct Mail<'a> {
            recipient: &'a str,
            link: &'a str,
            purpose: &'a str,
        }
        let bytes = Zeroizing::new(
            serde_json::to_vec(&Mail {
                recipient: &stored,
                link: &link,
                purpose,
            })
            .map_err(|_| Error::Unavailable)?,
        );
        let payload = self.config.seal(&id, subject, &bytes)?;
        let now: i64 = sqlx::query_scalar("SELECT public.ms_now()")
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| Error::Unavailable)?;
        let ttl = if purpose == "invite" {
            86400000
        } else {
            900000
        };
        let old:Vec<String>=sqlx::query_scalar("UPDATE platform_iam.staff_mail_tokens SET consumed_at=$3 WHERE subject_id=$1 AND purpose=$2 AND consumed_at IS NULL RETURNING id")
            .bind(subject).bind(purpose).bind(now).fetch_all(&mut **tx).await.map_err(|_|Error::Unavailable)?;
        for old in old {
            sqlx::query("UPDATE platform_iam.staff_mail_outbox SET status='cancelled',payload=NULL,lease_id=NULL,lease_until=NULL WHERE id=$1 AND status='pending'").bind(old).execute(&mut **tx).await.map_err(|_|Error::Unavailable)?;
        }
        sqlx::query("INSERT INTO platform_iam.staff_mail_tokens(id,subject_id,purpose,token_hash,realm,scope_tenant_id,password_fingerprint,email_fingerprint,created_at,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)")
            .bind(&id).bind(subject).bind(purpose).bind(fingerprint(&token)).bind(realm).bind(tenant).bind(fingerprint(&e.get::<String,_>("password_hash"))).bind(fingerprint(&stored)).bind(now).bind(now+ttl).execute(&mut **tx).await.map_err(|_|Error::Unavailable)?;
        sqlx::query("INSERT INTO platform_iam.staff_mail_outbox(id,subject_id,scope_tenant_id,payload,available_at,expires_at) VALUES($1,$2,$3,$4,$5,$6)")
            .bind(&id).bind(subject).bind(tenant).bind(payload).bind(now).bind(now+ttl).execute(&mut **tx).await.map_err(|_|Error::Unavailable)?;
        audit(
            tx,
            subject,
            tenant,
            &id,
            if purpose == "invite" {
                "invitation_queued"
            } else {
                "recovery_queued"
            },
        )
        .await
    }
    /// Token possession authorizes only replacing this employee's password. No
    /// session, MFA bypass, role/activation grant or delivery acknowledgement.
    pub async fn complete(
        &self,
        policy: &LoginPolicy,
        realm: &str,
        token: &str,
        password: &str,
    ) -> Result<()> {
        if token.len() != 54
            || !token.starts_with("staff_mail_")
            || !token[11..]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(Error::Unauthorized);
        }
        crate::domain::aggregate::staff_management::validate_password(password)?;
        // Reject an unguessable but nonexistent capability before Argon2 work.
        let known:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.staff_mail_tokens WHERE token_hash=$1 AND realm=$2 AND consumed_at IS NULL AND expires_at>public.ms_now())")
            .bind(fingerprint(token)).bind(realm).fetch_one(&self.pool).await.map_err(|_|Error::Unavailable)?;
        if !known {
            return Err(Error::Unauthorized);
        }
        let hash = crate::application::handlers::command::crypto::hash_password(password)
            .await
            .map_err(|_| Error::Unavailable)?;
        let mut tx = transaction(&self.pool).await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let subject:String=sqlx::query_scalar("SELECT subject_id FROM platform_iam.staff_mail_tokens WHERE token_hash=$1 AND realm=$2 AND consumed_at IS NULL AND expires_at>public.ms_now()")
            .bind(fingerprint(token)).bind(realm).fetch_optional(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?.ok_or(Error::Unauthorized)?;
        let e=sqlx::query("SELECT tenant_id,password_hash,email,attrs FROM platform_iam.flare_iam_employees WHERE id=$1 AND is_active FOR UPDATE").bind(&subject).fetch_optional(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?.ok_or(Error::Unauthorized)?;
        let tenant: Option<String> = e.get("tenant_id");
        if !allowed(policy, tenant.as_deref()) {
            return Err(Error::Unauthorized);
        }
        if let Some(tenant) = &tenant {
            let active: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM platform_catalog_read.tenants WHERE id=$1 AND is_active)",
            )
            .bind(tenant)
            .fetch_one(&mut **fence.transaction())
            .await
            .map_err(|_| Error::Unavailable)?;
            if !active {
                return Err(Error::Unauthorized);
            }
        }
        let row=sqlx::query("SELECT * FROM platform_iam.staff_mail_tokens WHERE token_hash=$1 AND realm=$2 AND consumed_at IS NULL AND expires_at>public.ms_now() FOR UPDATE")
            .bind(fingerprint(token)).bind(realm).fetch_optional(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?.ok_or(Error::Unauthorized)?;
        if row.get::<Option<String>, _>("scope_tenant_id") != tenant
            || row.get::<String, _>("password_fingerprint")
                != fingerprint(&e.get::<String, _>("password_hash"))
            || row.get::<String, _>("email_fingerprint")
                != fingerprint(
                    &e.try_get::<String, _>("email")
                        .map_err(|_| Error::Unauthorized)?,
                )
            || (row.get::<String, _>("purpose") == "invite"
                && e.get::<serde_json::Value, _>("attrs")["must_change_password"] != true)
        {
            return Err(Error::Unauthorized);
        }
        let id: String = row.get("id");
        if crate::application::handlers::command::crypto::verify_password(
            password,
            &e.get::<String, _>("password_hash"),
        )
        .await
        {
            return Err(flare_admin_kernel::fault::Fault::validation(
                "error.auth.passwordUnchanged",
            )
            .into());
        }
        sqlx::query("UPDATE platform_iam.flare_iam_employees SET password_hash=$2,attrs=attrs-'must_change_password',updated_at=public.ms_now() WHERE id=$1").bind(&subject).bind(hash).execute(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?;
        staff_management::revoke_credentials(fence.transaction(), &subject, true).await?;
        // All older invitation/recovery links and pending deliveries are invalidated.
        sqlx::query("UPDATE platform_iam.staff_mail_tokens SET consumed_at=COALESCE(consumed_at,public.ms_now()) WHERE subject_id=$1").bind(&subject).execute(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?;
        sqlx::query("UPDATE platform_iam.staff_mail_outbox SET status='cancelled',payload=NULL,lease_id=NULL,lease_until=NULL WHERE subject_id=$1 AND status='pending'").bind(&subject).execute(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?;
        fence
            .prepare_persisted(&self.keys, self.outbox.as_ref(), true)
            .await?;
        audit(
            &mut tx,
            &subject,
            tenant.as_deref(),
            &id,
            "password_replaced",
        )
        .await?;
        let live: bool = sqlx::query_scalar(
            "SELECT expires_at>public.ms_now() FROM platform_iam.staff_mail_tokens WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| Error::Unavailable)?;
        if !live {
            return Err(Error::Unauthorized);
        }
        tx.commit().await.map_err(|_| Error::Unavailable)
    }
}
