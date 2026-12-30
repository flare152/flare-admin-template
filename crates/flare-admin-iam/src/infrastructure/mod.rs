use crate::domain::aggregate::staff_authority::StaffAuthority;
use crate::domain::aggregate::staff_preferences::StaffPreferences;
use crate::domain::read_repo::{IdentityReadModel, StaffAuthorityReadModel};
use crate::domain::write_repo::IdentityRepository;
use crate::domain::{Actor, Login, Profile};
use async_trait::async_trait;
use flare_admin_kernel::persistence::map_error;
use flare_admin_kernel::{Error, Result};
use serde_json::{Value, json};
#[derive(Clone)]
pub struct Postgres {
    pub pool: sqlx::PgPool,
    pub host: crate::domain::ports::IamHost,
}
#[async_trait]
impl StaffAuthorityReadModel for Postgres {
    async fn authority(
        &self,
        subject: &str,
        tenant: Option<&str>,
    ) -> Result<crate::domain::aggregate::staff_authority::StaffAuthority> {
        Postgres::authority(self, subject, tenant).await
    }
    async fn credential_authority(
        &self,
        subject: &str,
        tenant: Option<&str>,
        credential: &str,
    ) -> Result<crate::domain::aggregate::staff_authority::StaffAuthority> {
        Postgres::credential_authority(self, subject, tenant, credential).await
    }
}
impl Postgres {
    /// Resolve a verified credential and its original scope in one authoritative
    /// REPEATABLE READ snapshot: the session family or personal token must still be live for
    /// this subject and scope (an MFA-enrolled session also still assured), then the extended
    /// authority is read. A signed context is not a permission grant.
    pub async fn credential_authority(
        &self,
        subject: &str,
        tenant: Option<&str>,
        credential: &str,
    ) -> Result<StaffAuthority> {
        let (authority, _, tx) = self.read_credential(subject, tenant, credential).await?;
        tx.commit().await.map_err(map_error)?;
        Ok(authority)
    }

    // Complete any additional credential reads in this same read-only snapshot.
    async fn read_credential(
        &self,
        subject: &str,
        tenant: Option<&str>,
        credential: &str,
    ) -> Result<(
        StaffAuthority,
        i64,
        sqlx::Transaction<'static, sqlx::Postgres>,
    )> {
        let scope = tenant
            .map(crate::domain::aggregate::rbac::role_binding::BindingScope::tenant)
            .transpose()
            .map_err(|_| Error::Unauthorized)?
            .unwrap_or(crate::domain::aggregate::rbac::role_binding::BindingScope::Platform);
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
        let (query, id) = if let Some(id) = credential.strip_prefix("session:") {
            (
                "SELECT s.access_expires_at FROM platform_iam.flare_auth_refresh_sessions s WHERE s.sid=$1 AND s.user_id=$2 AND s.scope_tenant_id IS NOT DISTINCT FROM $3 AND s.revoked_at IS NULL AND s.access_expires_at>public.ms_now() AND NOT EXISTS(SELECT 1 FROM platform_iam.flare_auth_session_revocations r WHERE r.jti=s.access_jti) AND NOT EXISTS(SELECT 1 FROM platform_iam.flare_staff_mfa_credentials c WHERE c.user_id=s.user_id AND c.enabled_at IS NOT NULL AND (s.mfa_credential_id IS DISTINCT FROM c.credential_id OR s.mfa_verified_at IS NULL OR s.mfa_verified_at<c.enabled_at OR s.mfa_verified_at>public.ms_now()))",
                id,
            )
        } else if let Some(id) = credential.strip_prefix("pat:") {
            (
                "SELECT p.expires_at FROM platform_iam.flare_auth_personal_tokens p WHERE p.id=$1 AND p.user_id=$2 AND p.scope_tenant_id IS NOT DISTINCT FROM $3 AND p.revoked_at IS NULL AND p.expires_at>public.ms_now()",
                id,
            )
        } else {
            return Err(Error::Unauthorized);
        };
        if id.is_empty() || id.len() > 128 {
            return Err(Error::Unauthorized);
        }
        let until: i64 = sqlx::query_scalar(query)
            .bind(id)
            .bind(subject)
            .bind(tenant)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_error)?
            .ok_or(Error::Unauthorized)?;
        let authority =
            crate::infrastructure::postgres_write::rbac::pg::role_bindings::extended_authority(
                &mut tx, &self.host, subject, &scope,
            )
            .await?;
        if authority.role_ids.is_empty() && !authority.must_change_password {
            return Err(Error::Unauthorized);
        }
        Ok((authority, until, tx))
    }

    /// One authoritative snapshot, shared by HTTP authentication and PAT introspection; it
    /// carries what the host adds (`extended_authority`).
    pub async fn authority(
        &self,
        subject: &str,
        tenant: Option<&str>,
    ) -> Result<crate::domain::aggregate::staff_authority::StaffAuthority> {
        let scope = tenant
            .map(crate::domain::aggregate::rbac::role_binding::BindingScope::tenant)
            .transpose()
            .map_err(|_| Error::Unauthorized)?
            .unwrap_or(crate::domain::aggregate::rbac::role_binding::BindingScope::Platform);
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        // One snapshot for the catalog codes and everything the host's ports add.
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
        let authority =
            crate::infrastructure::postgres_write::rbac::pg::role_bindings::extended_authority(
                &mut tx, &self.host, subject, &scope,
            )
            .await?;
        if authority.role_ids.is_empty() && !authority.must_change_password {
            return Err(Error::Unauthorized);
        }
        tx.commit().await.map_err(map_error)?;
        Ok(authority)
    }
    /// IAM projection version for a newly signed staff claim. This is an individual read,
    /// not a transactionally consistent snapshot of version, roles and application scope.
    pub async fn staff_permission_version(&self) -> Result<u64> {
        let version: Option<i64> =
            sqlx::query_scalar("SELECT version FROM platform_iam.flare_role_bundle_state")
                .fetch_optional(&self.pool)
                .await
                .map_err(map_error)?;
        Ok(u64::try_from(version.unwrap_or(0)).unwrap_or(0))
    }
}
#[async_trait]
impl IdentityReadModel for Postgres {
    async fn credentials(&self, b: &Login) -> Result<Actor> {
        // A platform username is not privileged. Resolve an unambiguous account in the
        // selected realm; shared-entry platform admission is checked by LoginPolicy.
        let rows: Vec<(String, Option<String>, String)> = sqlx::query_as(
            "SELECT e.id,e.tenant_id,e.password_hash FROM platform_iam.flare_iam_employees e
             LEFT JOIN platform_catalog_read.tenants t ON t.id=e.tenant_id
             WHERE lower(btrim(e.username))=lower(btrim($1)) AND e.is_active
             AND (e.tenant_id IS NULL OR (t.code=$2 AND t.is_active)) LIMIT 2",
        )
        .bind(&b.username)
        .bind(&b.tenant_code)
        .fetch_all(&self.pool)
        .await
        .map_err(map_error)?;
        if rows.len() != 1 {
            return Err(Error::Unauthorized);
        }
        let (id, tenant, hash) = &rows[0];
        if !flare_admin_iam::application::handlers::command::crypto::verify_password(
            &b.password,
            hash,
        )
        .await
        {
            return Err(Error::Unauthorized);
        }
        Ok(self
            .authority(id, tenant.as_deref())
            .await?
            .actor(id, &self.host.catalog))
    }
    async fn profile(&self, a: &Actor) -> Result<Value> {
        // A platform employee may hold a real binding in a tenant while
        // keeping a NULL home realm. Resolve the selected scope through the same
        // authority reader, not by mistaking the selected tenant for home.
        let scope = a
            .tenant_id
            .as_deref()
            .map(crate::domain::aggregate::rbac::role_binding::BindingScope::tenant)
            .transpose()
            .map_err(|_| Error::Unauthorized)?
            .unwrap_or(crate::domain::aggregate::rbac::role_binding::BindingScope::Platform);
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
        let authority =
            crate::infrastructure::postgres_write::rbac::pg::role_bindings::staff_authority(
                &mut tx, &a.id, &scope,
            )
            .await?;
        if authority.role_ids.is_empty() && !authority.must_change_password {
            return Err(Error::Unauthorized);
        }
        let row: Option<(
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Value,
            Value,
        )> = sqlx::query_as(
            "SELECT username,display_name,avatar,phone,email,attrs,preferences
                FROM platform_iam.flare_iam_employees
                WHERE id=$1 AND is_active",
        )
        .bind(&a.id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_error)?;
        let (username, name, avatar, phone, email, attrs, preferences) =
            row.ok_or(Error::NotFound)?;
        let must_change = crate::domain::credential_change_required(&attrs);
        tx.commit().await.map_err(map_error)?;
        Ok(
            json!({"id":a.id,"username":username,"name":name,"display_name":name,
            "avatar":avatar,"phone":phone,"email":email,"account_kind":"employee",
            "tenant_id":a.tenant_id,"must_change_password":must_change,
            "preferences":preferences}),
        )
    }
}
#[async_trait]
impl IdentityRepository for Postgres {
    async fn attempt(&self, key: &str) -> Result<i32> {
        sqlx::query_scalar("INSERT INTO platform_iam.flare_login_attempts AS login_attempts(key,attempts,window_at) VALUES($1,1,ms_now()) ON CONFLICT(key) DO UPDATE SET attempts=CASE WHEN login_attempts.window_at<ms_now()-300000 THEN 1 ELSE login_attempts.attempts+1 END,window_at=CASE WHEN login_attempts.window_at<ms_now()-300000 THEN ms_now() ELSE login_attempts.window_at END RETURNING attempts")
            .bind(key)
            .fetch_one(&self.pool)
            .await
            .map_err(map_error)
    }
    async fn update_profile(&self, a: &Actor, b: Profile) -> Result<()> {
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        let password = b.password.filter(|p| !p.is_empty());
        let hash = if let Some(p) = password {
            // Lock the employee row so a concurrent reset/change cannot invalidate a
            // separate pre-read between verification and writing the new password.
            let current_hash: String = sqlx::query_scalar(
                "SELECT password_hash FROM platform_iam.flare_iam_employees WHERE id=$1 AND tenant_id IS NOT DISTINCT FROM $2 FOR UPDATE",
            )
            .bind(&a.id)
            .bind(&a.tenant_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_error)?
            .ok_or(Error::NotFound)?;
            let verified = match b.current_password.as_deref() {
                Some(current) => {
                    flare_admin_iam::application::handlers::command::crypto::verify_password(
                        current,
                        &current_hash,
                    )
                    .await
                }
                None => false,
            };
            if !verified {
                return Err(Error::bad("当前密码不正确"));
            }
            Some(
                flare_admin_iam::application::handlers::command::crypto::hash_password(&p)
                    .await
                    .map_err(|_| Error::Unavailable)?,
            )
        } else {
            None
        };
        let n=sqlx::query("UPDATE platform_iam.flare_iam_employees SET display_name=$3,avatar=COALESCE($4,avatar),phone=COALESCE($5,phone),email=COALESCE($6,email),password_hash=COALESCE($7,password_hash),attrs=CASE WHEN $7::text IS NULL THEN attrs ELSE attrs - 'must_change_password' END WHERE id=$1 AND tenant_id IS NOT DISTINCT FROM $2")
            .bind(&a.id)
            .bind(&a.tenant_id)
            .bind(b.display_name)
            .bind(b.avatar)
            .bind(b.phone)
            .bind(b.email)
            .bind(hash.as_deref())
            .execute(&mut *tx)
            .await
            .map_err(map_error)?.rows_affected();
        if n == 0 {
            return Err(Error::NotFound);
        }
        // A password change ends every existing credential through the employee trigger
        // (refresh families, access jti, personal tokens); this response still returns the
        // updated profile.
        tx.commit().await.map_err(map_error)
    }
    async fn save_preferences(&self, a: &Actor, p: &StaffPreferences) -> Result<()> {
        // Personal to the account, not tenant data: a platform member working inside a tenant
        // keeps one set. `updated_at` stays the account's own change time.
        let value = serde_json::to_value(p).map_err(|_| Error::Unavailable)?;
        let n = sqlx::query(
            "UPDATE platform_iam.flare_iam_employees SET preferences=$2 WHERE id=$1 AND is_active",
        )
        .bind(&a.id)
        .bind(value)
        .execute(&self.pool)
        .await
        .map_err(map_error)?
        .rows_affected();
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }
}

pub mod adapters;
pub mod postgres_read;
pub mod postgres_write;
