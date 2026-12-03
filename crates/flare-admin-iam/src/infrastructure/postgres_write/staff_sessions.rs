//! PostgreSQL store for cookie staff sessions and personal access tokens (migration 0042).
use super::super::{Postgres, postgres_write::role_bundle::RoleBundleTransaction};
use crate::{
    application::handlers::command::staff_sessions::PAT_MAX_PER_USER,
    domain::aggregate::staff_session::{NewRefreshSession, PersonalToken, RefreshRecord, Rotation},
    domain::write_repo::StaffSessionStore,
    domain::{
        Actor,
        aggregate::refresh_lifetime::{
            REFRESH_ABSOLUTE_TTL_MS, REFRESH_IDLE_TTL_MS, RefreshLifetime,
        },
    },
};
use async_trait::async_trait;
use flare_admin_kernel::persistence::map_error;
use flare_admin_kernel::{Error, Result};
use sqlx::Row;

const EMPLOYEE_LIVE: &str = "e.is_active AND (e.tenant_id IS NULL OR t.is_active)";

async fn actor(store: &Postgres, id: String, row: &sqlx::postgres::PgRow) -> Result<Actor> {
    let tenant_id: Option<String> = row.get("tenant_id");
    Ok(store
        .authority(&id, tenant_id.as_deref())
        .await?
        .actor(&id, &store.host.catalog))
}

fn token(row: &sqlx::postgres::PgRow) -> PersonalToken {
    PersonalToken {
        id: row.get("id"),
        name: row.get("name"),
        created_at: row.get("created_at"),
        expires_at: row.get("expires_at"),
        last_used_at: row.get("last_used_at"),
        revoked_at: row.get("revoked_at"),
    }
}

async fn revoke_access(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    jti: &str,
    expires_at_ms: i64,
    now_ms: i64,
) -> Result<()> {
    if expires_at_ms <= now_ms {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO platform_iam.flare_auth_session_revocations(jti,expires_at) VALUES($1,$2) ON CONFLICT(jti) DO NOTHING",
    )
    .bind(jti)
    .bind(expires_at_ms)
    .execute(&mut **tx)
    .await
    .map_err(map_error)?;
    Ok(())
}

#[async_trait]
impl StaffSessionStore for Postgres {
    async fn start(
        &self,
        s: NewRefreshSession,
        attempt_key: &str,
        presented_password: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        let current_hash: String = sqlx::query_scalar(&format!(
            "SELECT e.password_hash FROM platform_iam.flare_iam_employees e LEFT JOIN platform_catalog_read.tenants t ON t.id=e.tenant_id \
             WHERE e.id=$1 AND {EMPLOYEE_LIVE} FOR UPDATE OF e"
        ))
        .bind(&s.user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_error)?
        .ok_or(Error::Unauthorized)?;
        if !flare_admin_iam::application::handlers::command::crypto::verify_password(
            presented_password,
            &current_hash,
        )
        .await
        {
            return Err(Error::Unauthorized);
        }
        sqlx::query(
            "INSERT INTO platform_iam.flare_auth_refresh_sessions(sid,user_id,refresh_hash,csrf_nonce,access_jti,access_expires_at,generation,created_at,last_rotated_at) VALUES($1,$2,$3,$4,$5,$6,0,$7,$7)",
        )
        .bind(&s.sid)
        .bind(&s.user_id)
        .bind(&s.refresh_hash)
        .bind(&s.csrf_nonce)
        .bind(&s.access_jti)
        .bind(s.access_expires_at_ms)
        .bind(s.now_ms)
        .execute(&mut *tx)
        .await
        .map_err(map_error)?;
        sqlx::query("DELETE FROM platform_iam.flare_login_attempts WHERE key=$1")
            .bind(attempt_key)
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
        tx.commit().await.map_err(map_error)
    }
    async fn find_refresh(&self, refresh_hash: &str) -> Result<Option<RefreshRecord>> {
        let Some(row) = sqlx::query(&format!(
            "SELECT s.sid,s.user_id,s.csrf_nonce,s.access_jti,s.access_expires_at,s.generation,s.created_at,s.last_rotated_at,s.revoked_at,e.username,s.scope_tenant_id AS tenant_id,e.attrs \
             FROM platform_iam.flare_auth_refresh_sessions s JOIN platform_iam.flare_iam_employees e ON e.id=s.user_id LEFT JOIN platform_catalog_read.tenants t ON t.id=e.tenant_id \
             WHERE s.refresh_hash=$1 AND {EMPLOYEE_LIVE}"
        ))
        .bind(refresh_hash)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_error)?
        else {
            return Ok(None);
        };
        let generation: i64 = row.get("generation");
        let lifetime = RefreshLifetime::restore(
            row.get("created_at"),
            row.get("last_rotated_at"),
            u64::try_from(generation).map_err(|_| Error::Unauthorized)?,
            row.get("revoked_at"),
        )
        .map_err(|_| Error::Unauthorized)?;
        Ok(Some(RefreshRecord {
            sid: row.get("sid"),
            csrf_nonce: row.get("csrf_nonce"),
            access_jti: row.get("access_jti"),
            access_expires_at_ms: row.get("access_expires_at"),
            lifetime,
            actor: actor(self, row.get("user_id"), &row).await?,
        }))
    }
    async fn rotate(&self, r: Rotation<'_>) -> Result<()> {
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        // Serialize with password and deactivation writes, exactly like the Bearer rotation: the
        // employee transaction's revocation cannot miss an uncommitted replacement token.
        sqlx::query_scalar::<_, String>(
            "SELECT id FROM platform_iam.flare_iam_employees WHERE id=$1 AND tenant_id IS NOT DISTINCT FROM $2 AND is_active FOR UPDATE",
        )
        .bind(&r.record.actor.id)
        .bind(&r.record.actor.tenant_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_error)?
        .ok_or(Error::Unauthorized)?;
        // The lifetime was planned before the row lock; re-check both deadlines on database time
        // so a rotation that waited behind another transaction cannot extend an expired family.
        let updated = sqlx::query(
            "UPDATE platform_iam.flare_auth_refresh_sessions SET refresh_hash=$3,access_jti=$4,access_expires_at=$5,generation=$6,last_rotated_at=$7 \
             WHERE sid=$1 AND refresh_hash=$2 AND generation=$8 AND revoked_at IS NULL \
             AND ms_now() < LEAST(last_rotated_at+$9,created_at+$10)",
        )
        .bind(&r.record.sid)
        .bind(r.presented_hash)
        .bind(&r.refresh_hash)
        .bind(&r.access_jti)
        .bind(r.access_expires_at_ms)
        .bind(i64::try_from(r.next.generation()).map_err(|_| Error::Unauthorized)?)
        .bind(r.next.last_rotated_at_ms())
        .bind(i64::try_from(r.record.lifetime.generation()).map_err(|_| Error::Unauthorized)?)
        .bind(REFRESH_IDLE_TTL_MS)
        .bind(REFRESH_ABSOLUTE_TTL_MS)
        .execute(&mut *tx)
        .await
        .map_err(map_error)?
        .rows_affected();
        if updated != 1 {
            return Err(Error::Unauthorized);
        }
        revoke_access(
            &mut tx,
            &r.record.access_jti,
            r.record.access_expires_at_ms,
            r.next.last_rotated_at_ms(),
        )
        .await?;
        tx.commit().await.map_err(map_error)
    }
    async fn revoke_family(&self, sid: &str, now_ms: i64) -> Result<()> {
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        let current = sqlx::query(
            "UPDATE platform_iam.flare_auth_refresh_sessions SET revoked_at=$2 WHERE sid=$1 AND revoked_at IS NULL RETURNING access_jti,access_expires_at",
        )
        .bind(sid)
        .bind(now_ms)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_error)?;
        if let Some(row) = current {
            revoke_access(
                &mut tx,
                &row.get::<String, _>("access_jti"),
                row.get("access_expires_at"),
                now_ms,
            )
            .await?;
        }
        tx.commit().await.map_err(map_error)
    }
    async fn access_actor(&self, sid: &str, jti: &str, user_id: &str) -> Result<Option<Actor>> {
        let row = sqlx::query(&format!(
            "SELECT e.username,s.scope_tenant_id AS tenant_id,e.attrs FROM platform_iam.flare_auth_refresh_sessions s \
             JOIN platform_iam.flare_iam_employees e ON e.id=s.user_id LEFT JOIN platform_catalog_read.tenants t ON t.id=e.tenant_id \
             WHERE s.sid=$1 AND s.access_jti=$2 AND s.user_id=$3 AND s.revoked_at IS NULL AND {EMPLOYEE_LIVE} \
             AND NOT EXISTS(SELECT 1 FROM platform_iam.flare_auth_session_revocations r WHERE r.jti=$2) \
             AND NOT EXISTS(SELECT 1 FROM platform_iam.flare_staff_mfa_credentials c WHERE c.user_id=e.id AND c.enabled_at IS NOT NULL \
               AND (s.mfa_credential_id IS DISTINCT FROM c.credential_id OR s.mfa_verified_at IS NULL OR s.mfa_verified_at<c.enabled_at OR s.mfa_verified_at>public.ms_now()))"
        ))
        .bind(sid)
        .bind(jti)
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_error)?;
        match row {
            Some(row) => Ok(Some(actor(self, user_id.to_string(), &row).await?)),
            None => Ok(None),
        }
    }
    async fn employee_actor(&self, user_id: &str) -> Result<Option<Actor>> {
        let row = sqlx::query(&format!(
            "SELECT e.username,e.tenant_id,e.attrs FROM platform_iam.flare_iam_employees e \
             LEFT JOIN platform_catalog_read.tenants t ON t.id=e.tenant_id WHERE e.id=$1 AND {EMPLOYEE_LIVE}"
        ))
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_error)?;
        match row {
            Some(row) => Ok(Some(actor(self, user_id.to_string(), &row).await?)),
            None => Ok(None),
        }
    }
    async fn issue_personal_token(
        &self,
        a: &Actor,
        name: &str,
        token_hash: &str,
        expires_at_ms: i64,
    ) -> Result<PersonalToken> {
        self.issue_personal_token_for_session(a, name, token_hash, expires_at_ms, None)
            .await
    }
    async fn list_personal_tokens(&self, user_id: &str) -> Result<Vec<PersonalToken>> {
        let rows = sqlx::query(
            "SELECT id,name,created_at,expires_at,last_used_at,revoked_at FROM platform_iam.flare_auth_personal_tokens \
             WHERE user_id=$1 ORDER BY created_at DESC,id DESC LIMIT 100",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_error)?;
        Ok(rows.iter().map(token).collect())
    }
    async fn revoke_personal_token(&self, user_id: &str, id: &str, now_ms: i64) -> Result<bool> {
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        let row = sqlx::query(
            "UPDATE platform_iam.flare_auth_personal_tokens SET revoked_at=$3 WHERE id=$2 AND user_id=$1 AND revoked_at IS NULL RETURNING scope_tenant_id",
        )
        .bind(user_id)
        .bind(id)
        .bind(now_ms)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_error)?;
        if let Some(row) = &row {
            let tenant: Option<String> = row.get("scope_tenant_id");
            flare_admin_audit::api::transaction::record(
                &mut flare_admin_kernel::InTx::of(&mut tx),
                user_id,
                tenant.as_deref(),
                None,
                "personal_token",
                id,
                "revoke",
            )
            .await?;
        }
        tx.commit().await.map_err(map_error)?;
        Ok(row.is_some())
    }
    async fn personal_token_actor(
        &self,
        token_hash: &str,
        now_ms: i64,
    ) -> Result<Option<(Actor, String)>> {
        let Some(row) = sqlx::query(&format!(
            "SELECT p.id AS token_id,p.last_used_at,e.id AS user_id,e.username,p.scope_tenant_id AS tenant_id,e.attrs \
             FROM platform_iam.flare_auth_personal_tokens p JOIN platform_iam.flare_iam_employees e ON e.id=p.user_id \
             LEFT JOIN platform_catalog_read.tenants t ON t.id=e.tenant_id \
             WHERE p.token_hash=$1 AND p.revoked_at IS NULL AND p.expires_at>ms_now() AND {EMPLOYEE_LIVE}"
        )).bind(token_hash).fetch_optional(&self.pool).await.map_err(map_error)? else {return Ok(None);};
        let token_id: String = row.get("token_id");
        if row
            .get::<Option<i64>, _>("last_used_at")
            .is_none_or(|used| used < now_ms - 60_000)
        {
            sqlx::query(
                "UPDATE platform_iam.flare_auth_personal_tokens SET last_used_at=$2 WHERE id=$1",
            )
            .bind(&token_id)
            .bind(now_ms)
            .execute(&self.pool)
            .await
            .map_err(map_error)?;
        }
        let actor = actor(self, row.get("user_id"), &row).await?;
        if actor.must_change_password {
            return Ok(None);
        }
        Ok(Some((actor, token_id)))
    }
}
impl Postgres {
    /// Same owning transaction checks freshness and creates the personal token.
    /// None never bypasses an enrolled employee's MFA requirement.
    pub async fn issue_personal_token_for_session(
        &self,
        a: &Actor,
        name: &str,
        token_hash: &str,
        expires_at_ms: i64,
        sid: Option<&str>,
    ) -> Result<PersonalToken> {
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        RoleBundleTransaction::lock(&mut tx).await?;
        sqlx::query_scalar::<_, String>(
            "SELECT id FROM platform_iam.flare_iam_employees WHERE id=$1 AND is_active FOR UPDATE",
        )
        .bind(&a.id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_error)?
        .ok_or(Error::Unauthorized)?;
        let scope = a
            .tenant_id
            .as_deref()
            .map(crate::domain::aggregate::rbac::role_binding::BindingScope::tenant)
            .transpose()
            .map_err(|_| Error::Unauthorized)?
            .unwrap_or(crate::domain::aggregate::rbac::role_binding::BindingScope::Platform);
        let current =
            crate::infrastructure::postgres_write::rbac::pg::role_bindings::staff_authority(
                &mut tx, &a.id, &scope,
            )
            .await?;
        if current.must_change_password
            || current.role_ids.is_empty()
            || expires_at_ms <= current.now_ms
        {
            return Err(Error::Forbidden);
        }
        // The named session must be a live session of this staff member in this scope: the MFA
        // freshness check below binds it only when MFA is enabled.
        if let Some(sid) = sid {
            super::bound_staff_sessions::mfa::lock_interactive(
                &mut tx,
                &a.id,
                a.tenant_id.as_deref(),
                sid,
                false,
            )
            .await?;
        }
        super::bound_staff_sessions::mfa::require_fresh_in_tx(
            &mut tx,
            &a.id,
            a.tenant_id.as_deref(),
            sid.unwrap_or(""),
        )
        .await?;
        let expires_at_ms = current
            .earliest_expiry_ms
            .map(|deadline| deadline.min(expires_at_ms))
            .unwrap_or(expires_at_ms);
        let live: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM platform_iam.flare_auth_personal_tokens WHERE user_id=$1 AND revoked_at IS NULL AND expires_at>ms_now()",
        )
        .bind(&a.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_error)?;
        if live >= PAT_MAX_PER_USER {
            return Err(Error::bad("个人令牌数量已达上限"));
        }
        let row = sqlx::query(
            "INSERT INTO platform_iam.flare_auth_personal_tokens(user_id,name,token_hash,expires_at,scope_tenant_id) VALUES($1,$2,$3,$4,$5) \
             RETURNING id,name,created_at,expires_at,last_used_at,revoked_at",
        )
        .bind(&a.id)
        .bind(name)
        .bind(token_hash)
        .bind(expires_at_ms)
        .bind(&a.tenant_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_error)?;
        flare_admin_audit::api::transaction::record(
            &mut flare_admin_kernel::InTx::of(&mut tx),
            &a.id,
            a.tenant_id.as_deref(),
            None,
            "personal_token",
            &row.get::<String, _>("id"),
            "issue",
        )
        .await?;
        tx.commit().await.map_err(map_error)?;
        Ok(token(&row))
    }
}
