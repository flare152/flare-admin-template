//! Explicit initial-platform owner creation. No default tenant, username
//! privilege shortcut, old superuser relation, or silent repair of an existing DB.
use super::role_bundle::{IamKeys, ProjectionOutbox, RoleBundleTransaction};
use crate::infrastructure::postgres_write::rbac::pg::role_bindings;
use flare_admin_kernel::{Error, Result};
use serde::Serialize;
use sqlx::{PgPool, Postgres, Transaction};

#[derive(Serialize)]
pub struct InitializedAdministrator {
    pub admin_id: String,
    pub username: String,
    pub created: bool,
    pub must_change_password: bool,
}
async fn current(tx: &mut Transaction<'_, Postgres>) -> Result<Option<InitializedAdministrator>> {
    let row:Option<(String,String,bool)>=sqlx::query_as("SELECT e.id,e.username,COALESCE((e.attrs->>'must_change_password')::boolean,false) FROM platform_iam.role_bindings b JOIN platform_iam.flare_iam_roles r ON r.id=b.role_id JOIN platform_iam.flare_iam_employees e ON e.id=b.subject_id WHERE b.scope_type='platform' AND b.scope_id='' AND b.expires_at IS NULL AND r.builtin_key='platform_admin' AND r.scope_type='platform' AND e.tenant_id IS NULL AND e.is_active ORDER BY e.created_at,e.id LIMIT 1")
        .fetch_optional(&mut **tx).await.map_err(|_|Error::Unavailable)?;
    Ok(row.map(
        |(admin_id, username, must_change_password)| InitializedAdministrator {
            admin_id,
            username,
            created: false,
            must_change_password,
        },
    ))
}
pub async fn require_initialized(pool: &PgPool) -> Result<InitializedAdministrator> {
    let mut tx = pool.begin().await.map_err(|_| Error::Unavailable)?;
    let result = current(&mut tx).await?.ok_or_else(|| {
        Error::Conflict(
            "platform requires explicit bootstrap with a real platform_admin binding".into(),
        )
    })?;
    tx.commit().await.map_err(|_| Error::Unavailable)?;
    Ok(result)
}
pub async fn initialize(
    pool: &PgPool,
    catalog: &crate::domain::aggregate::rbac::permission_catalog::PermissionCatalog,
    username: &str,
    password: &str,
    keys: &IamKeys,
    outbox: &dyn ProjectionOutbox,
) -> Result<InitializedAdministrator> {
    flare_admin_kernel::required(username, "bootstrap username", 128)?;
    if username.trim() != username || username.chars().any(char::is_control) {
        return Err(Error::bad("invalid bootstrap username"));
    }
    crate::domain::aggregate::staff_management::validate_password(password)?;
    if keys
        .jwks
        .get("keys")
        .and_then(|v| v.as_array())
        .is_none_or(|k| k.is_empty())
    {
        return Err(Error::bad(
            "bootstrap requires an IAM public verification key",
        ));
    }
    let hash = crate::application::handlers::command::crypto::hash_password(password)
        .await
        .map_err(|_| Error::Unavailable)?;
    let mut tx = pool.begin().await.map_err(|_| Error::Unavailable)?;
    sqlx::query("SET LOCAL lock_timeout='2s';")
        .execute(&mut *tx)
        .await
        .map_err(|_| Error::Unavailable)?;
    sqlx::query("SET LOCAL statement_timeout='5s';")
        .execute(&mut *tx)
        .await
        .map_err(|_| Error::Unavailable)?;
    let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
    if let Some(existing) = current(fence.transaction()).await? {
        if existing.username != username {
            return Err(Error::Conflict(
                "platform is already initialized with another administrator".into(),
            ));
        }
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        return Ok(existing);
    }
    let occupied: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.flare_iam_employees)")
            .fetch_one(fence.transaction().as_mut())
            .await
            .map_err(|_| Error::Unavailable)?;
    if occupied {
        return Err(Error::Conflict("existing staff without an active platform owner require explicit development data resolution".into()));
    }
    role_bindings::seed_new_defaults(&mut fence, catalog).await?;
    let id = flare_admin_kernel::snowflake::global_next_id_string()?;
    sqlx::query("INSERT INTO platform_iam.flare_iam_employees(id,username,display_name,password_hash,attrs) VALUES($1,$2,'Platform administrator',$3,'{\"must_change_password\":true}')")
        .bind(&id).bind(username).bind(hash).execute(fence.transaction().as_mut()).await.map_err(|_|Error::Unavailable)?;
    let binding=sqlx::query("INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) SELECT $1,id,'platform','' FROM platform_iam.flare_iam_roles WHERE builtin_key='platform_admin' AND scope_type='platform'")
        .bind(&id).execute(fence.transaction().as_mut()).await.map_err(|_|Error::Unavailable)?;
    if binding.rows_affected() != 1 {
        return Err(Error::Conflict(
            "initial administrator requires exactly one real platform role".into(),
        ));
    }
    fence.prepare_persisted(keys, outbox, true).await?;
    tx.commit().await.map_err(|_| Error::Unavailable)?;
    Ok(InitializedAdministrator {
        admin_id: id,
        username: username.into(),
        created: true,
        must_change_password: true,
    })
}
