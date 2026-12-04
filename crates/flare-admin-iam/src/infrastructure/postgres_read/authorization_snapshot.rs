use crate::domain::{
    aggregate::{
        authorization_snapshot::{
            AuthorizationSnapshot, PersonalTokenDigest, SessionRevocations, SubjectGrant,
        },
        rbac::role_binding::BindingScope,
    },
    read_repo::IamReadRepository,
};
use crate::infrastructure::{
    Postgres, postgres_write::rbac::pg::role_bindings::extended_authorities,
};
use async_trait::async_trait;
use flare_admin_kernel::{Error, Result, persistence::map_error};
use sqlx::PgConnection;

/// A verifier snapshot is bounded in full. An oversized result is refused so
/// missing rows can never appear to be authoritative revocations or denials.
const MAX_SUBJECTS: usize = 4_096;
const MAX_TOKEN_DIGESTS: usize = 16_384;

#[async_trait]
impl IamReadRepository for Postgres {
    async fn authorization_snapshot(&self, scope: &BindingScope) -> Result<AuthorizationSnapshot> {
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
        let epoch: Option<i64> = sqlx::query_scalar(
            "SELECT version FROM platform_iam.flare_role_bundle_state WHERE singleton=1",
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_error)?;
        let epoch = u64::try_from(epoch.unwrap_or(0)).map_err(|_| Error::Unavailable)?;
        let subjects = subjects(&mut tx, scope).await?;
        let subjects: Vec<_> = subjects.iter().map(String::as_str).collect();
        let grants: Vec<_> = extended_authorities(&mut tx, &self.host, &subjects, scope)
            .await?
            .into_iter()
            .filter(|(_, authority)| {
                !authority.role_ids.is_empty() || authority.must_change_password
            })
            .map(|(subject_id, authority)| SubjectGrant::from_authority(subject_id, authority))
            .collect();
        let mut tokens = token_digests(&mut tx, scope).await?;
        tokens.retain(|token| {
            grants
                .binary_search_by(|grant| grant.subject_id.cmp(&token.subject_id))
                .is_ok_and(|index| !grants[index].must_change_password)
        });
        tx.commit().await.map_err(map_error)?;
        AuthorizationSnapshot::new(epoch, scope.id(), grants, tokens)
    }
    async fn session_revocations(&self) -> Result<SessionRevocations> {
        let (permission_epoch, jtis): (i64, Vec<String>) = sqlx::query_as(
            "SELECT COALESCE((SELECT version FROM platform_iam.flare_role_bundle_state WHERE singleton=1),0),
             ARRAY(SELECT jti FROM platform_iam.flare_auth_session_revocations
                   WHERE expires_at>public.ms_now() ORDER BY jti LIMIT 4097)",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(map_error)?;
        if jtis.len() > 4096 {
            return Err(Error::Unavailable);
        }
        Ok(SessionRevocations {
            permission_epoch: u64::try_from(permission_epoch).map_err(|_| Error::Unavailable)?,
            jtis,
        })
    }
}

async fn subjects(conn: &mut PgConnection, scope: &BindingScope) -> Result<Vec<String>> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT e.id FROM platform_iam.flare_iam_employees e WHERE e.is_active
           AND (($1='platform' AND e.tenant_id IS NULL)
             OR ($1='tenant' AND EXISTS(
               SELECT 1 FROM platform_catalog_read.tenants t WHERE t.id=$2 AND t.is_active)
               AND (e.tenant_id=$2 OR (e.tenant_id IS NULL AND EXISTS(
                 SELECT 1 FROM platform_iam.role_bindings b
                 WHERE b.subject_id=e.id AND b.scope_type=$1 AND b.scope_id=$2
                   AND (b.expires_at IS NULL OR b.expires_at>public.ms_now()))))))
           ORDER BY e.id COLLATE \"C\" LIMIT $3",
    )
    .bind(scope.kind())
    .bind(scope.id())
    .bind(MAX_SUBJECTS as i64 + 1)
    .fetch_all(conn)
    .await
    .map_err(map_error)?;
    if rows.len() > MAX_SUBJECTS {
        return Err(Error::Unavailable);
    }
    Ok(rows)
}

async fn token_digests(
    conn: &mut PgConnection,
    scope: &BindingScope,
) -> Result<Vec<PersonalTokenDigest>> {
    let rows: Vec<(String, String, String, i64)> = sqlx::query_as(
        "SELECT p.id,p.user_id,p.token_hash,p.expires_at FROM platform_iam.flare_auth_personal_tokens p
           JOIN platform_iam.flare_iam_employees e ON e.id=p.user_id
           WHERE p.scope_tenant_id IS NOT DISTINCT FROM NULLIF($1,'')
             AND p.revoked_at IS NULL AND p.expires_at>public.ms_now() AND e.is_active
             AND (e.tenant_id IS NULL OR e.tenant_id=p.scope_tenant_id)
             AND (p.scope_tenant_id IS NULL OR EXISTS(
               SELECT 1 FROM platform_catalog_read.tenants t WHERE t.id=p.scope_tenant_id AND t.is_active))
           ORDER BY p.id COLLATE \"C\" LIMIT $2",
    )
    .bind(scope.id())
    .bind(MAX_TOKEN_DIGESTS as i64 + 1)
    .fetch_all(conn)
    .await
    .map_err(map_error)?;
    if rows.len() > MAX_TOKEN_DIGESTS {
        return Err(Error::Unavailable);
    }
    Ok(rows
        .into_iter()
        .map(
            |(token_id, subject_id, digest, expires_at_ms)| PersonalTokenDigest {
                token_id,
                subject_id,
                digest,
                expires_at_ms,
            },
        )
        .collect())
}
