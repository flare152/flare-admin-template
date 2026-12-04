//! Tenant persistence. Authorization is re-evaluated under the IAM publisher fence; the tenant,
//! its owner, its role-change event and the audit record commit together.
pub mod job_parent;
pub mod tenant_parent;

use crate::domain::aggregate::{
    CreateTenant, InitialOwner, TENANTS_CREATE, TENANTS_READ, TENANTS_UPDATE, UpdateTenant, code,
    name, request_key,
};
use crate::domain::ports::TenantHook;
use crate::domain::read_repo::TenantReadModel;
use crate::domain::write_repo::TenantRepository;
use async_trait::async_trait;
use flare_admin_iam::api::{
    Actor, BindingScope, IamHost, IamKeys, PreparedTenantInitialAdmin, RoleBundleTransaction,
    TenantInitialAdminPayload, TenantProvisioner, prepare_initial_admin, staff_authority,
};
use flare_admin_kernel::{
    Error, InTx, Result,
    persistence::unit_of_work::{reserve, stage_response},
};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres as Pg, Row, Transaction};
use std::sync::Arc;

const TENANT_JSON: &str = "jsonb_build_object('tenant_id',o.id,'code',o.code,'name',o.name,'is_active',o.is_active,'revision',o.revision,'created_at',o.created_at,'updated_at',o.updated_at)";

#[derive(Clone)]
pub struct Postgres {
    pool: PgPool,
    keys: IamKeys,
    iam: IamHost,
    hook: Arc<dyn TenantHook>,
}
impl Postgres {
    pub fn new(pool: PgPool, keys: IamKeys, iam: IamHost, hook: Arc<dyn TenantHook>) -> Self {
        Self {
            pool,
            keys,
            iam,
            hook,
        }
    }

    /// Creates a tenant with its owner inside the caller's transaction, for a flow that commits
    /// the tenant together with its own writes (an onboarding unit of work). The same
    /// authorization, IAM provisioning, role-bundle intent and audit as `create_tenant`, without
    /// its request-key replay: the caller's command owns idempotency. The caller commits.
    ///
    /// It takes IAM's global role-bundle lock, held until the caller commits, and caps the
    /// rest of the caller's transaction at a 2 s lock wait and a 5 s statement (or the
    /// stricter limits already set). Call it early in the unit of work, before slow work.
    ///
    /// `authorized_by` is the catalog permission code that authorizes this provisioning (the
    /// host's own command, say); the actor must hold it, live in this transaction, and be
    /// platform staff. A code outside the injected catalog is refused.
    pub async fn provision_tenant_in(
        &self,
        tx: &mut InTx<'_>,
        actor: &Actor,
        input: CreateTenant,
        authorized_by: &str,
    ) -> Result<Value> {
        if self
            .iam
            .catalog
            .codes()
            .binary_search_by(|code| code.as_str().cmp(authorized_by))
            .is_err()
        {
            return Err(Error::bad(
                "tenant provisioning names a permission outside the catalog",
            ));
        }
        input.validate()?;
        let (code, name) = (code(&input.code)?, name(&input.name)?);
        let owner = prepare_owner(input.owner).await?;
        // A savepoint in the caller's transaction: released into it on success, rolled back
        // on its own on failure, so the caller's transaction stays usable either way.
        let mut tx = sqlx::Connection::begin(tx.connection())
            .await
            .map_err(storage)?;
        limit(&mut tx).await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        authorize_creation(&mut fence, actor, authorized_by).await?;
        let (tenant_id, _) = self.provision(fence, actor, code, name, owner).await?;
        let value = tenant(&mut tx, &tenant_id).await?;
        tx.commit().await.map_err(storage)?;
        Ok(value)
    }

    /// Inserts the tenant, provisions its IAM (owner and built-in roles), stages the
    /// role-bundle intent and records the audit effects, all in `tx`.
    async fn provision(
        &self,
        mut fence: RoleBundleTransaction<'_, '_>,
        actor: &Actor,
        code: &str,
        name: &str,
        owner: PreparedTenantInitialAdmin,
    ) -> Result<(String, String)> {
        let tenant_id = flare_admin_kernel::snowflake::global_next_id_string()?;
        let owner_id = owner.id.clone();
        sqlx::query(
            "INSERT INTO platform_catalog.tenants(id,code,name,settings) VALUES($1,$2,$3,'{}')",
        )
        .bind(&tenant_id)
        .bind(code)
        .bind(name)
        .execute(&mut **fence.transaction())
        .await
        .map_err(write_error)?;
        let staff = TenantProvisioner::provision_in_tx(
            &mut fence,
            &self.iam.catalog,
            &tenant_id,
            Some(owner),
        )
        .await?;
        staff.verify_in_tx(fence.transaction()).await?;
        for (aggregate, id, action) in [
            ("tenant", tenant_id.as_str(), "created"),
            ("employee", owner_id.as_str(), "initial_owner_created"),
        ] {
            flare_admin_audit::api::transaction::record(
                &mut InTx::of(fence.transaction()),
                &actor.id,
                Some(&tenant_id),
                None,
                aggregate,
                id,
                action,
            )
            .await?;
        }
        fence.prepare(&self.iam, &self.keys, true).await?;
        Ok((tenant_id, owner_id))
    }
    async fn tx(&self) -> Result<Transaction<'static, Pg>> {
        let mut tx = self.pool.begin().await.map_err(storage)?;
        limit(&mut tx).await?;
        Ok(tx)
    }
}

#[async_trait]
impl TenantReadModel for Postgres {
    async fn tenants(
        &self,
        actor: &Actor,
        keyword: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Value> {
        if keyword.len() > 256 {
            return Err(Error::bad("search exceeds limit"));
        }
        let mut tx = self.tx().await?;
        authorize(&mut tx, actor, actor.tenant_id.as_deref(), TENANTS_READ).await?;
        let rows: Vec<Value> = sqlx::query_scalar(&format!("SELECT {TENANT_JSON} FROM platform_catalog.tenants o WHERE ($1::text IS NULL OR o.id=$1) AND ($2='' OR o.code ILIKE '%'||$2||'%' OR o.name ILIKE '%'||$2||'%') ORDER BY o.created_at DESC,o.id LIMIT $3 OFFSET $4"))
            .bind(&actor.tenant_id).bind(keyword).bind(limit.clamp(1, 200)).bind(offset.max(0))
            .fetch_all(&mut *tx).await.map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(Value::Array(rows))
    }
    async fn tenant(&self, actor: &Actor, tenant_id: &str) -> Result<Value> {
        let mut tx = self.tx().await?;
        authorize(&mut tx, actor, Some(tenant_id), TENANTS_READ).await?;
        let result = tenant(&mut tx, tenant_id).await?;
        tx.commit().await.map_err(storage)?;
        Ok(result)
    }
}

#[async_trait]
impl TenantRepository for Postgres {
    async fn create_tenant(&self, actor: &Actor, key: &str, input: CreateTenant) -> Result<Value> {
        request_key(key)?;
        input.validate()?;
        let (code, name) = (code(&input.code)?, name(&input.name)?);
        // No plaintext password in request records, logs or events.
        let fingerprint = json!({"code":code,"name":name,"owner":{"username":input.owner.username.trim(),"display_name":input.owner.display_name.trim(),"phone":input.owner.phone,"email":input.owner.email}});
        let password = input.owner.password.clone();
        let owner = prepare_owner(input.owner).await?;
        let mut tx = self.tx().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        authorize_creation(&mut fence, actor, TENANTS_CREATE).await?;
        if let Some(row) = sqlx::query("SELECT tenant_id,owner_id,input,created_by FROM platform_catalog.tenant_creations WHERE request_key=$1")
            .bind(key).fetch_optional(&mut **fence.transaction()).await.map_err(storage)?
        {
            if row.get::<Value, _>("input") != fingerprint
                || row.get::<String, _>("created_by") != actor.id
                || !flare_admin_iam::api::owner_password_matches(fence.transaction(), &row.get::<String, _>("owner_id"), &password).await?
            {
                return Err(Error::Conflict("idempotency key already used with another request".into()));
            }
            let value = tenant(fence.transaction(), &row.get::<String, _>("tenant_id")).await?;
            tx.commit().await.map_err(storage)?;
            return Ok(value);
        }
        let (tenant_id, owner_id) = self.provision(fence, actor, code, name, owner).await?;
        sqlx::query("INSERT INTO platform_catalog.tenant_creations(request_key,tenant_id,owner_id,input,created_by) VALUES($1,$2,$3,$4,$5)")
            .bind(key).bind(&tenant_id).bind(&owner_id).bind(fingerprint).bind(&actor.id)
            .execute(&mut *tx).await.map_err(write_error)?;
        let result = tenant(&mut tx, &tenant_id).await?;
        tx.commit().await.map_err(storage)?;
        Ok(result)
    }

    async fn update_tenant(
        &self,
        actor: &Actor,
        tenant_id: &str,
        input: UpdateTenant,
    ) -> Result<Value> {
        if let Some(value) = &input.name {
            name(value)?;
        }
        if input.revision < 0 || (input.name.is_none() && input.is_active.is_none()) {
            return Err(Error::bad(
                "tenant patch requires fields and a nonnegative revision",
            ));
        }
        let mut tx = self.tx().await?;
        reserve(&mut tx).await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        authorize(fence.transaction(), actor, Some(tenant_id), TENANTS_UPDATE).await?;
        // Only platform staff disable or reactivate a tenant; its owner may edit its profile.
        if input.is_active.is_some() && actor.tenant_id.is_some() {
            return Err(Error::Forbidden);
        }
        let active: bool = sqlx::query_scalar(
            "SELECT is_active FROM platform_catalog.tenants WHERE id=$1 FOR UPDATE",
        )
        .bind(tenant_id)
        .fetch_optional(&mut **fence.transaction())
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)?;
        let row = sqlx::query("UPDATE platform_catalog.tenants SET name=COALESCE($2,name),is_active=COALESCE($3,is_active),revision=revision+1,updated_at=public.ms_now() WHERE id=$1 AND revision=$4 RETURNING id")
            .bind(tenant_id).bind(input.name.as_deref().map(str::trim)).bind(input.is_active).bind(input.revision)
            .fetch_optional(&mut **fence.transaction()).await.map_err(storage)?;
        if row.is_none() {
            return Err(Error::Conflict(
                "resource changed; reload before saving".into(),
            ));
        }
        if let Some(next) = input.is_active.filter(|next| *next != active) {
            flare_admin_iam::api::revoke_tenant_access(fence.transaction(), tenant_id).await?;
            fence.prepare(&self.iam, &self.keys, true).await?;
            self.hook
                .activity_changed(&mut InTx::of(&mut tx), tenant_id, next)
                .await?;
        }
        let result = tenant(&mut tx, tenant_id).await?;
        // Audit names the change by what it did: a suspension or resumption, else an update.
        let action = match input.is_active {
            Some(false) if active => "suspended",
            Some(true) if !active => "resumed",
            _ => "updated",
        };
        flare_admin_audit::api::transaction::record(
            &mut InTx::of(&mut tx),
            &actor.id,
            Some(tenant_id),
            None,
            "tenant",
            tenant_id,
            action,
        )
        .await?;
        stage_response(&mut tx, &result).await?;
        tx.commit().await.map_err(storage)?;
        Ok(result)
    }
}

/// This context's transaction limits: at most a 2 s lock wait and a 5 s statement, never
/// loosening stricter inherited ones; `set_config(.., true)` keeps them local to `tx`.
async fn limit(tx: &mut Transaction<'_, Pg>) -> Result<()> {
    sqlx::query("SELECT set_config('lock_timeout',LEAST(COALESCE(NULLIF((SELECT setting::bigint FROM pg_settings WHERE name='lock_timeout'),0),2000),2000)::text||'ms',true),set_config('statement_timeout',LEAST(COALESCE(NULLIF((SELECT setting::bigint FROM pg_settings WHERE name='statement_timeout'),0),5000),5000)::text||'ms',true)")
        .execute(&mut **tx).await.map_err(storage)?;
    Ok(())
}

/// Platform staff holding the creation permission, under the IAM publisher fence.
/// Platform staff holding `permission` (`TENANTS_CREATE` for the template's own command).
async fn authorize_creation(
    fence: &mut RoleBundleTransaction<'_, '_>,
    actor: &Actor,
    permission: &str,
) -> Result<()> {
    authorize(fence.transaction(), actor, None, permission).await?;
    if actor.tenant_id.is_some() {
        return Err(Error::Forbidden);
    }
    Ok(())
}

/// The first owner's prepared account (password hashed before any transaction work).
async fn prepare_owner(owner: InitialOwner) -> Result<PreparedTenantInitialAdmin> {
    Ok(prepare_initial_admin(TenantInitialAdminPayload {
        username: owner.username,
        password: owner.password,
        display_name: Some(owner.display_name),
        phone: owner.phone,
        email: owner.email,
        attrs: json!({"must_change_password":true}),
        role_code: "tenant_owner".into(),
    })
    .await
    .map_err(|_| Error::bad("initial owner preparation failed"))?
    .into_admin())
}

async fn authorize(
    tx: &mut Transaction<'_, Pg>,
    actor: &Actor,
    tenant_id: Option<&str>,
    permission: &str,
) -> Result<()> {
    if actor.tenant_id.is_some() && tenant_id != actor.tenant_id.as_deref() {
        return Err(Error::Forbidden);
    }
    let scope = actor
        .tenant_id
        .as_deref()
        .map(BindingScope::tenant)
        .transpose()
        .map_err(|_| Error::Forbidden)?
        .unwrap_or(BindingScope::Platform);
    let authority = staff_authority(tx, &actor.id, &scope).await?;
    if authority.tenant_id != actor.tenant_id
        || authority.must_change_password
        || !authority.permissions.contains(permission)
    {
        return Err(Error::Forbidden);
    }
    Ok(())
}
async fn tenant(tx: &mut Transaction<'_, Pg>, tenant_id: &str) -> Result<Value> {
    sqlx::query_scalar(&format!(
        "SELECT {TENANT_JSON} FROM platform_catalog.tenants o WHERE id=$1"
    ))
    .bind(tenant_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?
    .ok_or(Error::NotFound)
}
fn storage(_: sqlx::Error) -> Error {
    Error::Unavailable
}
fn write_error(e: sqlx::Error) -> Error {
    if e.as_database_error()
        .is_some_and(|d| d.is_unique_violation())
    {
        Error::Conflict("resource code or request key already exists".into())
    } else {
        Error::Unavailable
    }
}
