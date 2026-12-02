use crate::domain::identity::*;
use async_trait::async_trait;
use flare_admin_kernel::infrastructure::map_error;
use flare_admin_kernel::{Error, Result};
use serde_json::{Value, json};
use sqlx::Row;
use std::sync::Arc;
pub fn fingerprint(token: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(token.as_bytes()))
}
#[derive(Clone)]
pub struct Jwt(pub Arc<flare_admin_kernel::Hs256AccessJwt>);
impl TokenProvider for Jwt {
    fn issue(&self, a: &Actor) -> Result<String> {
        self.0
            .issue(&a.id, &a.role, a.tenant_id.as_deref())
            .map_err(|_| Error::Unauthorized)
    }
    fn validate(&self, token: &str) -> Result<Claims> {
        let c = self.0.validate(token).map_err(|_| Error::Unauthorized)?;
        Ok(Claims {
            id: c.sub,
            role: c.role,
            tenant_id: c.tenant_id,
        })
    }
}
#[derive(Clone)]
pub struct Postgres {
    pub pool: sqlx::PgPool,
}
impl Postgres {
    fn iam(
        &self,
    ) -> crate::application::IamService<
        crate::infrastructure::rbac::SqlxIamRepository<crate::domain::cache::NoOpPermissionCache>,
    > {
        crate::application::IamService::new(crate::infrastructure::rbac::SqlxIamRepository::new(
            self.pool.clone(),
            Arc::new(crate::domain::cache::NoOpPermissionCache),
        ))
    }
}
#[async_trait]
impl IdentityReadModel for Postgres {
    async fn credentials(&self, b: &Login) -> Result<Actor> {
        let e = self
            .iam()
            .queries()
            .authenticate_employee(
                &b.username,
                &b.password,
                b.tenant_code.as_deref(),
                Some("superAdmin"),
            )
            .await
            .map_err(|_| Error::Unauthorized)?;
        if let Some(t) = &e.tenant_id {
            let active: bool =
                sqlx::query_scalar("SELECT is_active FROM flare_iam_tenants WHERE id=$1")
                    .bind(t)
                    .fetch_one(&self.pool)
                    .await
                    .map_err(map_error)?;
            if !active {
                return Err(Error::Forbidden);
            }
        }
        let role = if e.tenant_id.is_none() {
            "super_admin"
        } else {
            "admin"
        };
        Ok(Actor {
            id: e.id,
            name: e.username,
            tenant_id: e.tenant_id,
            role: role.into(),
        })
    }
    async fn session(&self, token: &str, c: &Claims) -> Result<Actor> {
        let row=sqlx::query("SELECT e.username,e.tenant_id FROM flare_auth_sessions a JOIN flare_iam_employees e ON e.id=a.user_id LEFT JOIN flare_iam_tenants t ON t.id=e.tenant_id WHERE a.token_hash=$1 AND a.user_id=$2 AND a.expires_at>ms_now() AND e.is_active AND (e.tenant_id IS NULL OR t.is_active)")
            .bind(fingerprint(token))
            .bind(&c.id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_error)?.ok_or(Error::Unauthorized)?;
        Ok(Actor {
            id: c.id.clone(),
            name: row.get("username"),
            tenant_id: row.get("tenant_id"),
            role: c.role.clone(),
        })
    }
    async fn profile(&self, a: &Actor) -> Result<Value> {
        let e = self
            .iam()
            .queries()
            .get_employee(&a.id, a.tenant_id.as_deref())
            .await
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::NotFound)?;
        Ok(
            json!({"id":e.id,"username":e.username,"name":e.display_name,"display_name":e.display_name,"avatar":e.avatar,"phone":e.phone,"email":e.email,"account_kind":"employee","tenant_id":a.tenant_id}),
        )
    }
}
#[async_trait]
impl IdentityRepository for Postgres {
    async fn attempt(&self, key: &str) -> Result<i32> {
        sqlx::query_scalar("INSERT INTO flare_login_attempts(key,attempts,window_at) VALUES($1,1,ms_now()) ON CONFLICT(key) DO UPDATE SET attempts=CASE WHEN flare_login_attempts.window_at<ms_now()-300000 THEN 1 ELSE flare_login_attempts.attempts+1 END,window_at=CASE WHEN flare_login_attempts.window_at<ms_now()-300000 THEN ms_now() ELSE flare_login_attempts.window_at END RETURNING attempts")
            .bind(key)
            .fetch_one(&self.pool)
            .await
            .map_err(map_error)
    }
    async fn login(&self, key: &str, token: &str, a: &Actor) -> Result<()> {
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        sqlx::query("INSERT INTO flare_auth_sessions(token_hash,user_id,expires_at) VALUES($1,$2,ms_now()+3600000)").bind(fingerprint(token)).bind(&a.id).execute(&mut *tx).await.map_err(map_error)?;
        sqlx::query("DELETE FROM flare_login_attempts WHERE key=$1")
            .bind(key)
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
        tx.commit().await.map_err(map_error)
    }
    async fn rotate(&self, old: &str, new: &str, a: &Actor) -> Result<()> {
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        let n = sqlx::query("DELETE FROM flare_auth_sessions WHERE token_hash=$1")
            .bind(fingerprint(old))
            .execute(&mut *tx)
            .await
            .map_err(map_error)?
            .rows_affected();
        if n != 1 {
            return Err(Error::Unauthorized);
        }
        sqlx::query("INSERT INTO flare_auth_sessions(token_hash,user_id,expires_at) VALUES($1,$2,ms_now()+3600000)").bind(fingerprint(new)).bind(&a.id).execute(&mut *tx).await.map_err(map_error)?;
        tx.commit().await.map_err(map_error)
    }
    async fn logout(&self, token: &str) -> Result<()> {
        sqlx::query("DELETE FROM flare_auth_sessions WHERE token_hash=$1")
            .bind(fingerprint(token))
            .execute(&self.pool)
            .await
            .map_err(map_error)?;
        Ok(())
    }
    async fn update_profile(&self, a: &Actor, b: Profile) -> Result<()> {
        let hash = if let Some(p) = b.password.filter(|p| !p.is_empty()) {
            Some(flare_admin_kernel::hash_password(&p).map_err(|_| Error::Unavailable)?)
        } else {
            None
        };
        let n=sqlx::query("UPDATE flare_iam_employees SET display_name=$3,avatar=COALESCE($4,avatar),phone=COALESCE($5,phone),email=COALESCE($6,email),password_hash=COALESCE($7,password_hash) WHERE id=$1 AND tenant_id IS NOT DISTINCT FROM $2")
            .bind(&a.id)
            .bind(&a.tenant_id)
            .bind(b.display_name)
            .bind(b.avatar)
            .bind(b.phone)
            .bind(b.email)
            .bind(hash)
            .execute(&self.pool)
            .await
            .map_err(map_error)?.rows_affected();
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }
}
