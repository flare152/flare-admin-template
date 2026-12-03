//! The only normal staff/role/binding writer. Publisher fence -> fresh authority ->
//! row locks -> IAM mutation + credential revocation + durable RoleBundle -> COMMIT.
mod query;
pub use query::StaffManagementQueryHandler;

use super::role_bundle::{IamKeys, ProjectionOutbox, RoleBundleTransaction};
use crate::domain::aggregate::rbac::role_binding::BindingScope;
use crate::domain::aggregate::staff_authority::StaffAuthority;
use crate::domain::{Actor, aggregate::staff_management::*};
use crate::infrastructure::postgres_write::rbac::pg::role_bindings;
use flare_admin_kernel::{
    Error, Result,
    fault::{Fault, FaultKind},
};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone)]
pub struct StaffManagementCommandHandler {
    pool: PgPool,
    keys: IamKeys,
    outbox: Arc<dyn ProjectionOutbox>,
    host: crate::domain::ports::IamHost,
}
impl StaffManagementCommandHandler {
    pub fn new(
        pool: PgPool,
        keys: IamKeys,
        outbox: Arc<dyn ProjectionOutbox>,
        host: crate::domain::ports::IamHost,
    ) -> Self {
        Self {
            pool,
            keys,
            outbox,
            host,
        }
    }
    async fn transaction(&self) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        set_transaction_limits(&mut tx).await?;
        Ok(tx)
    }
    async fn finish(&self, fence: RoleBundleTransaction<'_, '_>, force: bool) -> Result<()> {
        fence
            .prepare_persisted(&self.keys, self.outbox.as_ref(), force)
            .await?;
        Ok(())
    }
    pub async fn create_employee(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        input: CreateEmployee,
    ) -> Result<Value> {
        input.validate()?;
        let hash = crate::application::handlers::command::crypto::hash_password(&input.password)
            .await
            .map_err(|_| Error::Unavailable)?;
        let mut tx = self.transaction().await?;
        // PostgreSQL retains the advisory lock until COMMIT, not the Rust borrow.
        RoleBundleTransaction::lock(&mut tx).await?;
        authorize(&mut tx, actor, scope, "admin:rbac:employees:create").await?;
        let id = flare_admin_kernel::snowflake::global_next_id_string()?;
        sqlx::query("INSERT INTO platform_iam.flare_iam_employees(id,tenant_id,username,display_name,password_hash,avatar,phone,email,attrs)
            VALUES($1,NULLIF($2,''),$3,$4,$5,$6,$7,$8,'{\"must_change_password\":true}')")
            .bind(&id).bind(scope.id()).bind(input.username.trim()).bind(input.display_name.trim()).bind(hash)
            .bind(input.avatar).bind(input.phone).bind(input.email).execute(&mut *tx).await.map_err(map_error)?;
        // Creating an unbound employee grants nothing; role assignment is a separate explicit command.
        let value = employee(&mut tx, scope, &id).await?;
        flare_admin_audit::api::transaction::record(
            &mut flare_admin_kernel::InTx::of(&mut tx),
            &actor.id,
            (scope.kind() == "tenant").then_some(scope.id()),
            None,
            "employee",
            &id,
            "created",
        )
        .await?;

        tx.commit().await.map_err(map_error)?;
        Ok(value)
    }
    /// `reason_stated`: the request states why. Disabling an active employee needs it; the check
    /// reads the locked stored state, so nothing changes when it is missing.
    pub async fn update_employee(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        id: &str,
        input: UpdateEmployee,
        reason_stated: bool,
    ) -> Result<Value> {
        validate_profile(&input)?;
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let auth = authorize(
            fence.transaction(),
            actor,
            scope,
            "admin:rbac:employees:update",
        )
        .await?;
        let was_active = lock_employee(fence.transaction(), scope, id).await?;
        manageable_subject(fence.transaction(), &auth, scope, id).await?;
        if was_active && input.is_active == Some(false) && !reason_stated {
            return Err(Fault::validation("error.audit.reasonRequired").into());
        }
        if input.is_active == Some(false) {
            protect_last_owner(fence.transaction(), id).await?;
        }
        sqlx::query("UPDATE platform_iam.flare_iam_employees SET display_name=COALESCE($2,display_name),is_active=COALESCE($3,is_active),
            avatar=COALESCE($4,avatar),phone=COALESCE($5,phone),email=COALESCE($6,email),updated_at=public.ms_now() WHERE id=$1")
            .bind(id).bind(input.display_name).bind(input.is_active).bind(input.avatar).bind(input.phone).bind(input.email)
            .execute(&mut **fence.transaction()).await.map_err(map_error)?;
        if input.is_active.is_some_and(|active| active != was_active) {
            revoke_credentials(fence.transaction(), id, true).await?;
            self.finish(fence, true).await?;
        }
        let value = employee(&mut tx, scope, id).await?;
        flare_admin_audit::api::transaction::record(
            &mut flare_admin_kernel::InTx::of(&mut tx),
            &actor.id,
            (scope.kind() == "tenant").then_some(scope.id()),
            None,
            "employee",
            id,
            "updated",
        )
        .await?;

        tx.commit().await.map_err(map_error)?;
        Ok(value)
    }
    pub async fn reset_password(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        id: &str,
        password: &str,
    ) -> Result<()> {
        validate_password(password)?;
        let hash = crate::application::handlers::command::crypto::hash_password(password)
            .await
            .map_err(|_| Error::Unavailable)?;
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let auth = authorize(
            fence.transaction(),
            actor,
            scope,
            "admin:rbac:employees:password",
        )
        .await?;
        lock_employee(fence.transaction(), scope, id).await?;
        manageable_subject(fence.transaction(), &auth, scope, id).await?;
        sqlx::query("UPDATE platform_iam.flare_iam_employees SET password_hash=$2,attrs=jsonb_set(attrs,'{must_change_password}','true'),updated_at=public.ms_now() WHERE id=$1")
            .bind(id).bind(hash).execute(&mut **fence.transaction()).await.map_err(map_error)?;
        revoke_credentials(fence.transaction(), id, true).await?;
        self.finish(fence, true).await?;
        flare_admin_audit::api::transaction::record(
            &mut flare_admin_kernel::InTx::of(&mut tx),
            &actor.id,
            (scope.kind() == "tenant").then_some(scope.id()),
            None,
            "employee",
            id,
            "password_reset",
        )
        .await?;

        tx.commit().await.map_err(map_error)
    }
    pub async fn reset_mfa(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        sid: &str,
        id: &str,
    ) -> Result<bool> {
        if actor.id == id {
            return Err(Error::Forbidden);
        }
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let auth = authorize(
            fence.transaction(),
            actor,
            scope,
            "admin:rbac:employees:password",
        )
        .await?;
        super::bound_staff_sessions::mfa::require_enabled_fresh_in_tx(
            fence.transaction(),
            &actor.id,
            actor.tenant_id.as_deref(),
            sid,
        )
        .await
        .map_err(|error| match error {
            Error::Forbidden => Fault::new(
                FaultKind::Forbidden,
                "error.iam.staffMfaResetRequiresVerification",
            )
            .into(),
            other => other,
        })?;
        lock_employee(fence.transaction(), scope, id).await?;
        manageable_subject(fence.transaction(), &auth, scope, id).await?;
        let removed =
            sqlx::query("DELETE FROM platform_iam.flare_staff_mfa_credentials WHERE user_id=$1")
                .bind(id)
                .execute(&mut **fence.transaction())
                .await
                .map_err(map_error)?
                .rows_affected()
                != 0;
        if removed {
            revoke_credentials(fence.transaction(), id, true).await?;
            self.finish(fence, true).await?;
            flare_admin_audit::api::transaction::record(
                &mut flare_admin_kernel::InTx::of(&mut tx),
                &actor.id,
                (scope.kind() == "tenant").then_some(scope.id()),
                None,
                "employee",
                id,
                "mfa_reset",
            )
            .await?;
        }
        tx.commit().await.map_err(map_error)?;
        Ok(removed)
    }
    pub async fn delete_employee(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        id: &str,
    ) -> Result<()> {
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let auth = authorize(
            fence.transaction(),
            actor,
            scope,
            "admin:rbac:employees:delete",
        )
        .await?;
        lock_employee(fence.transaction(), scope, id).await?;
        manageable_subject(fence.transaction(), &auth, scope, id).await?;
        protect_last_owner(fence.transaction(), id).await?;
        revoke_credentials(fence.transaction(), id, true).await?;
        sqlx::query("DELETE FROM platform_iam.role_bindings WHERE subject_id=$1")
            .bind(id)
            .execute(&mut **fence.transaction())
            .await
            .map_err(map_error)?;
        sqlx::query("DELETE FROM platform_iam.flare_iam_employees WHERE id=$1")
            .bind(id)
            .execute(&mut **fence.transaction())
            .await
            .map_err(map_error)?;
        self.finish(fence, true).await?;
        flare_admin_audit::api::transaction::record(
            &mut flare_admin_kernel::InTx::of(&mut tx),
            &actor.id,
            (scope.kind() == "tenant").then_some(scope.id()),
            None,
            "employee",
            id,
            "deleted",
        )
        .await?;

        tx.commit().await.map_err(map_error)
    }
    pub async fn save_role(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        id: Option<&str>,
        input: RoleDefinition,
    ) -> Result<Value> {
        let action = if id.is_some() { "updated" } else { "created" };
        input.validate()?;
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let auth = authorize(
            fence.transaction(),
            actor,
            scope,
            if id.is_some() {
                "admin:rbac:roles:update"
            } else {
                "admin:rbac:roles:create"
            },
        )
        .await?;
        let new_id;
        let id = if let Some(id) = id {
            custom_role(fence.transaction(), &auth, scope, id).await?;
            sqlx::query("UPDATE platform_iam.flare_iam_roles SET code=$2,name=$3,description=$4,updated_at=public.ms_now() WHERE id=$1")
                .bind(id).bind(&input.code).bind(&input.name).bind(&input.description).execute(&mut **fence.transaction()).await.map_err(map_error)?;
            id
        } else {
            new_id = flare_admin_kernel::snowflake::global_next_id_string()?;
            sqlx::query("INSERT INTO platform_iam.flare_iam_roles(id,tenant_id,scope_type,code,name,description) VALUES($1,NULLIF($2,''),$3,$4,$5,$6)")
                .bind(&new_id).bind(scope.id()).bind(scope.kind()).bind(&input.code).bind(&input.name).bind(&input.description)
                .execute(&mut **fence.transaction()).await.map_err(map_error)?;
            &new_id
        };
        let value: Value = sqlx::query_scalar(&format!(
            "SELECT {ROLE_JSON} FROM platform_iam.flare_iam_roles r WHERE r.id=$1"
        ))
        .bind(id)
        .fetch_one(&mut **fence.transaction())
        .await
        .map_err(map_error)?;
        self.finish(fence, false).await?;
        flare_admin_audit::api::transaction::record(
            &mut flare_admin_kernel::InTx::of(&mut tx),
            &actor.id,
            (scope.kind() == "tenant").then_some(scope.id()),
            None,
            "role",
            id,
            action,
        )
        .await?;

        tx.commit().await.map_err(map_error)?;
        Ok(value)
    }
    pub async fn delete_role(&self, actor: &Actor, scope: &BindingScope, id: &str) -> Result<()> {
        self.change_role(actor, scope, id, None).await
    }
    pub async fn set_permissions(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        id: &str,
        codes: Vec<String>,
    ) -> Result<()> {
        if codes.len() > 1024 || codes.iter().any(|c| c.is_empty() || c.len() > 256) {
            return Err(Error::bad("invalid permission set"));
        }
        self.change_role(actor, scope, id, Some(codes.into_iter().collect()))
            .await
    }
    async fn change_role(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        id: &str,
        codes: Option<BTreeSet<String>>,
    ) -> Result<()> {
        let action = if codes.is_some() {
            "permissions_replaced"
        } else {
            "deleted"
        };
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let auth = authorize(
            fence.transaction(),
            actor,
            scope,
            if codes.is_some() {
                "admin:rbac:roles:assign"
            } else {
                "admin:rbac:roles:delete"
            },
        )
        .await?;
        let existing = custom_role(fence.transaction(), &auth, scope, id).await?;
        if codes.as_ref() == Some(&existing) {
            return tx.commit().await.map_err(map_error); // No grant/revocation/publication effect.
        }
        if let Some(codes) = &codes {
            let allowed: Vec<String> = sqlx::query_scalar("SELECT p.code FROM platform_iam.flare_iam_permissions p WHERE p.code=ANY($1::text[])
                AND ($2='platform' OR EXISTS(SELECT 1 FROM platform_iam.tenant_permissions t WHERE t.tenant_id=$3 AND t.permission_id=p.id))")
                .bind(codes.iter().cloned().collect::<Vec<_>>()).bind(scope.kind()).bind(scope.id())
                .fetch_all(&mut **fence.transaction()).await.map_err(map_error)?;
            if allowed.len() != codes.len()
                || (!platform_admin(&auth) && codes.iter().any(|c| !auth.permissions.contains(c)))
            {
                return Err(Error::Forbidden);
            }
        }
        let subjects: Vec<String> = sqlx::query_scalar("SELECT DISTINCT subject_id FROM platform_iam.role_bindings WHERE role_id=$1 ORDER BY subject_id")
            .bind(id).fetch_all(&mut **fence.transaction()).await.map_err(map_error)?;
        for subject in subjects {
            revoke_credentials(fence.transaction(), &subject, false).await?;
        }
        sqlx::query("DELETE FROM platform_iam.flare_iam_role_permissions WHERE role_id=$1")
            .bind(id)
            .execute(&mut **fence.transaction())
            .await
            .map_err(map_error)?;
        if let Some(codes) = codes {
            sqlx::query("INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT $1,id FROM platform_iam.flare_iam_permissions WHERE code=ANY($2::text[])")
                .bind(id).bind(codes.into_iter().collect::<Vec<_>>()).execute(&mut **fence.transaction()).await.map_err(map_error)?;
        } else {
            sqlx::query("DELETE FROM platform_iam.role_bindings WHERE role_id=$1")
                .bind(id)
                .execute(&mut **fence.transaction())
                .await
                .map_err(map_error)?;
            sqlx::query("DELETE FROM platform_iam.flare_iam_roles WHERE id=$1")
                .bind(id)
                .execute(&mut **fence.transaction())
                .await
                .map_err(map_error)?;
        }
        self.finish(fence, true).await?;
        flare_admin_audit::api::transaction::record(
            &mut flare_admin_kernel::InTx::of(&mut tx),
            &actor.id,
            (scope.kind() == "tenant").then_some(scope.id()),
            None,
            "role",
            id,
            action,
        )
        .await?;

        tx.commit().await.map_err(map_error)
    }
    pub async fn change_binding(
        &self,
        actor: &Actor,
        scope: &BindingScope,
        subject: &str,
        input: NewBinding,
        remove: bool,
    ) -> Result<bool> {
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        authorize(
            fence.transaction(),
            actor,
            scope,
            "admin:rbac:employees:assign_roles:manage",
        )
        .await?;
        lock_employee(fence.transaction(), scope, subject).await?;
        let changed = if remove {
            role_bindings::revoke(&mut fence, actor, scope, subject, &input.role_id).await?
        } else {
            role_bindings::grant(
                &mut fence,
                &self.host,
                actor,
                scope,
                subject,
                &input.role_id,
                input.expires_at,
            )
            .await?
        };
        self.finish(fence, false).await?;
        if changed {
            flare_admin_audit::api::transaction::record(
                &mut flare_admin_kernel::InTx::of(&mut tx),
                &actor.id,
                (scope.kind() == "tenant").then_some(scope.id()),
                None,
                "binding",
                &format!("{}:{}", subject, input.role_id),
                if remove { "revoked" } else { "granted" },
            )
            .await?;
        }

        tx.commit().await.map_err(map_error)?;
        Ok(changed)
    }
}

async fn set_transaction_limits(tx: &mut Transaction<'_, Postgres>) -> Result<()> {
    sqlx::query("SELECT set_config(name, LEAST(COALESCE(NULLIF(setting::bigint,0), ceiling), ceiling)::text||'ms', true)
        FROM pg_catalog.pg_settings JOIN (VALUES ('lock_timeout',2000), ('statement_timeout',5000)) AS budget(parameter,ceiling)
        ON name=parameter")
        .execute(&mut **tx).await.map_err(map_error)?;
    Ok(())
}

pub(super) async fn authorize(
    tx: &mut Transaction<'_, Postgres>,
    actor: &Actor,
    scope: &BindingScope,
    code: &str,
) -> Result<StaffAuthority> {
    let own = staff_scope(actor, scope)?;
    // Lock actor before authority; revoked/current-password state cannot race this command.
    let home: Option<String> = sqlx::query_scalar("SELECT tenant_id FROM platform_iam.flare_iam_employees WHERE id=$1 AND is_active FOR UPDATE")
        .bind(&actor.id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(map_error)?
        .ok_or(Error::Unauthorized)?;
    if home != actor.tenant_id {
        return Err(Error::Forbidden);
    }
    check_authority(tx, actor, &own, scope, code).await
}

fn staff_scope(actor: &Actor, scope: &BindingScope) -> Result<BindingScope> {
    let own = actor
        .tenant_id
        .as_deref()
        .map(BindingScope::tenant)
        .transpose()
        .map_err(|_| Error::Forbidden)?
        .unwrap_or(BindingScope::Platform);
    if own != BindingScope::Platform && &own != scope {
        return Err(Error::Forbidden);
    }
    Ok(own)
}

async fn check_authority(
    tx: &mut Transaction<'_, Postgres>,
    actor: &Actor,
    own: &BindingScope,
    scope: &BindingScope,
    code: &str,
) -> Result<StaffAuthority> {
    let authority = role_bindings::staff_authority(tx, &actor.id, own).await?;
    if authority.must_change_password || !authority.permissions.contains(code) {
        return Err(Error::Forbidden);
    }
    if let BindingScope::Tenant(tenant) = scope
        && scope != own
    {
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM platform_catalog_read.tenants WHERE id=$1 AND is_active)",
        )
        .bind(tenant)
        .fetch_one(&mut **tx)
        .await
        .map_err(map_error)?;
        if !active {
            return Err(Error::NotFound);
        }
    }
    Ok(authority)
}

fn platform_admin(auth: &StaffAuthority) -> bool {
    auth.tenant_id.is_none() && auth.builtin_keys.contains("platform_admin")
}
async fn lock_employee(
    tx: &mut Transaction<'_, Postgres>,
    scope: &BindingScope,
    id: &str,
) -> Result<bool> {
    sqlx::query_scalar("SELECT is_active FROM platform_iam.flare_iam_employees WHERE id=$1 AND tenant_id IS NOT DISTINCT FROM NULLIF($2,'') FOR UPDATE")
        .bind(id).bind(scope.id()).fetch_optional(&mut **tx).await.map_err(map_error)?.ok_or(Error::NotFound)
}
pub(super) async fn manageable_subject(
    tx: &mut Transaction<'_, Postgres>,
    auth: &StaffAuthority,
    scope: &BindingScope,
    subject: &str,
) -> Result<()> {
    if platform_admin(auth) {
        return Ok(());
    }
    // Never reset/disable/delete someone with grants beyond the current manager's own.
    let codes:Vec<String>=sqlx::query_scalar("SELECT DISTINCT p.code FROM platform_iam.role_bindings b JOIN platform_iam.flare_iam_role_permissions rp ON rp.role_id=b.role_id
        JOIN platform_iam.flare_iam_permissions p ON p.id=rp.permission_id WHERE b.subject_id=$1 AND b.scope_type=$2 AND b.scope_id=$3 AND (b.expires_at IS NULL OR b.expires_at>public.ms_now())")
        .bind(subject).bind(scope.kind()).bind(scope.id()).fetch_all(&mut **tx).await.map_err(map_error)?;
    if codes.iter().any(|p| !auth.permissions.contains(p)) {
        Err(Error::Forbidden)
    } else {
        Ok(())
    }
}
async fn protect_last_owner(tx: &mut Transaction<'_, Postgres>, subject: &str) -> Result<()> {
    let last: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.role_bindings b JOIN platform_iam.flare_iam_roles r ON r.id=b.role_id
        JOIN platform_iam.flare_iam_employees e ON e.id=b.subject_id WHERE b.subject_id=$1 AND e.is_active
        AND r.builtin_key IN ('tenant_owner','platform_admin') AND (b.expires_at IS NULL OR b.expires_at>public.ms_now())
        AND NOT EXISTS(SELECT 1 FROM platform_iam.role_bindings other JOIN platform_iam.flare_iam_employees person ON person.id=other.subject_id
          WHERE other.role_id=b.role_id AND other.subject_id<>$1 AND person.is_active AND (other.expires_at IS NULL OR other.expires_at>public.ms_now())))")
        .bind(subject).fetch_one(&mut **tx).await.map_err(map_error)?;
    if last {
        Err(Error::Conflict(
            "last active owner/administrator cannot be removed".into(),
        ))
    } else {
        Ok(())
    }
}
pub(super) async fn revoke_credentials(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    all: bool,
) -> Result<()> {
    sqlx::query("INSERT INTO platform_iam.flare_auth_session_revocations(jti,expires_at)
        SELECT access_jti,access_expires_at FROM platform_iam.flare_auth_refresh_sessions WHERE user_id=$1 AND access_expires_at>public.ms_now() ON CONFLICT DO NOTHING")
        .bind(subject).execute(&mut **tx).await.map_err(map_error)?;
    if all {
        sqlx::query("UPDATE platform_iam.flare_auth_refresh_sessions SET revoked_at=COALESCE(revoked_at,public.ms_now()) WHERE user_id=$1")
            .bind(subject).execute(&mut **tx).await.map_err(map_error)?;
        sqlx::query("UPDATE platform_iam.flare_auth_personal_tokens SET revoked_at=COALESCE(revoked_at,public.ms_now()) WHERE user_id=$1")
            .bind(subject).execute(&mut **tx).await.map_err(map_error)?;
    }
    Ok(())
}
async fn custom_role(
    tx: &mut Transaction<'_, Postgres>,
    auth: &StaffAuthority,
    scope: &BindingScope,
    id: &str,
) -> Result<BTreeSet<String>> {
    let builtin: Option<String> = sqlx::query_scalar("SELECT builtin_key FROM platform_iam.flare_iam_roles WHERE id=$1 AND scope_type=$2 AND tenant_id IS NOT DISTINCT FROM NULLIF($3,'') FOR UPDATE")
        .bind(id).bind(scope.kind()).bind(scope.id()).fetch_optional(&mut **tx).await.map_err(map_error)?.ok_or(Error::NotFound)?;
    if builtin.is_some() {
        return Err(Error::Conflict("built-in role is immutable".into()));
    }
    let codes: Vec<String> = sqlx::query_scalar("SELECT p.code FROM platform_iam.flare_iam_role_permissions rp JOIN platform_iam.flare_iam_permissions p ON p.id=rp.permission_id WHERE rp.role_id=$1")
        .bind(id).fetch_all(&mut **tx).await.map_err(map_error)?;
    if !platform_admin(auth) && codes.iter().any(|c| !auth.permissions.contains(c)) {
        return Err(Error::Forbidden);
    }
    Ok(codes.into_iter().collect())
}
async fn employee(
    tx: &mut Transaction<'_, Postgres>,
    scope: &BindingScope,
    id: &str,
) -> Result<Value> {
    sqlx::query_scalar(&format!("SELECT {EMPLOYEE_JSON} FROM platform_iam.flare_iam_employees e WHERE e.id=$1 AND e.tenant_id IS NOT DISTINCT FROM NULLIF($2,'')"))
        .bind(id).bind(scope.id()).fetch_optional(&mut **tx).await.map_err(map_error)?.ok_or(Error::NotFound)
}
const EMPLOYEE_JSON: &str = "jsonb_build_object('id',e.id,'tenant_id',e.tenant_id,'username',e.username,'display_name',e.display_name,'avatar',e.avatar,'phone',e.phone,'email',e.email,'has_password',length(e.password_hash)>0,'is_active',e.is_active,'must_change_password',COALESCE(e.attrs->'must_change_password','false'::jsonb)<>'false'::jsonb,'created_at',e.created_at,'updated_at',e.updated_at,
    'mfa_state', COALESCE((SELECT CASE WHEN c.enabled_at IS NULL THEN 'pending' ELSE 'bound' END
        FROM platform_iam.flare_staff_mfa_credentials c WHERE c.user_id=e.id), 'unbound'))";
const ROLE_JSON: &str = "jsonb_build_object('id',r.id,'tenant_id',r.tenant_id,'scope_type',r.scope_type,'code',r.code,'name',r.name,'description',r.description,'builtin_key',r.builtin_key,'permission_codes',COALESCE((SELECT jsonb_agg(p.code ORDER BY p.code) FROM platform_iam.flare_iam_role_permissions rp JOIN platform_iam.flare_iam_permissions p ON p.id=rp.permission_id WHERE rp.role_id=r.id),'[]'::jsonb))";

// Never log driver messages, constraint values, SQL or credential material from these writers.
fn map_error(error: sqlx::Error) -> Error {
    if let Some(db) = error.as_database_error() {
        if db.is_unique_violation() {
            return Error::Conflict("error.record.duplicate".into());
        }
        if db.is_foreign_key_violation() {
            return Error::bad("关联记录不存在或仍被引用");
        }
    }
    Error::Unavailable
}
