//! Target-model tenant staff initialization in the caller's fenced UOW.
//! No pool, transaction boundary, password hashing, Catalog DML or legacy seeds.
//! Explicitly selected by the coordinated target composition, never table fallback.
use crate::application::handlers::command::rbac::dto::{
    PreparedTenantInitialAdmin, TenantAdminUserDto,
};
use crate::domain::aggregate::rbac::builtin_roles::{BuiltinRoles, PermissionFacts, ScopeType};
use crate::domain::aggregate::rbac::permission_catalog::PermissionCatalog;
use crate::domain::aggregate::rbac::role_binding::BindingScope;
use crate::infrastructure::postgres_write::role_bundle::RoleBundleTransaction;
use flare_admin_kernel::{Error, Result};
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use std::collections::{BTreeMap, BTreeSet};

async fn facts(
    tx: &mut Transaction<'_, Postgres>,
    catalog: &PermissionCatalog,
) -> Result<BTreeMap<String, PermissionFacts>> {
    let codes: Vec<String> = sqlx::query_scalar(
        "SELECT code FROM platform_iam.flare_iam_permissions ORDER BY code LIMIT 8193 FOR SHARE",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|_| Error::Unavailable)?;
    if codes.len() > 8192 {
        return Err(Error::bad(
            "permission directory exceeds role initialization limit",
        ));
    }
    Ok(catalog.facts_for_codes(codes))
}

async fn ensure_roles(
    tx: &mut Transaction<'_, Postgres>,
    tenant: &str,
    rules: &BuiltinRoles,
    facts: &BTreeMap<String, PermissionFacts>,
    pool: &BTreeSet<String>,
) -> Result<bool> {
    let mut changed = false;
    for rule in rules.rules().filter(|r| r.scope_type == ScopeType::Tenant) {
        let present: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.flare_iam_roles WHERE tenant_id=$1 AND scope_type='tenant' AND builtin_key=$2)")
            .bind(tenant).bind(&rule.key).fetch_one(&mut **tx).await.map_err(|_| Error::Unavailable)?;
        if present {
            continue;
        } // Never reset an existing/customized builtin's grants.
        let collision: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.flare_iam_roles WHERE tenant_id=$1 AND lower(btrim(code))=$2)")
            .bind(tenant).bind(&rule.key).fetch_one(&mut **tx).await.map_err(|_| Error::Unavailable)?;
        if collision {
            return Err(Error::Conflict(
                "builtin role code requires explicit resolution".into(),
            ));
        }
        let id: String = sqlx::query_scalar(
            "INSERT INTO platform_iam.flare_iam_roles(tenant_id,scope_type,code,name,builtin_key)
            VALUES($1,'tenant',$2,$3,$2) RETURNING id",
        )
        .bind(tenant)
        .bind(&rule.key)
        .bind(&rule.name)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| Error::Unavailable)?;
        let selected: Vec<String> = rules
            .select(&rule.key, facts, pool)
            .map_err(|_| Error::Unavailable)?
            .into_iter()
            .collect();
        sqlx::query(
            "INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id)
            SELECT $1,id FROM platform_iam.flare_iam_permissions WHERE code=ANY($2::text[])",
        )
        .bind(id)
        .bind(selected)
        .execute(&mut **tx)
        .await
        .map_err(|_| Error::Unavailable)?;
        changed = true;
    }
    Ok(changed)
}

/// Migrator-only completion of previously missing tenant builtins. Existing
/// roles/grants/bindings are untouched, including deliberately empty/custom grants.
/// New roles have no bindings, so this cannot expand an existing subject's access.
pub async fn complete_existing_roles(
    fenced: &mut RoleBundleTransaction<'_, '_>,
    catalog: &PermissionCatalog,
) -> Result<()> {
    let (rules, facts) = (
        catalog.builtin_roles(),
        facts(fenced.transaction(), catalog).await?,
    );
    let tenants: Vec<String> =
        sqlx::query_scalar("SELECT id FROM platform_catalog_read.tenants ORDER BY id LIMIT 4097")
            .fetch_all(&mut **fenced.transaction())
            .await
            .map_err(|_| Error::Unavailable)?;
    if tenants.len() > 4096 {
        return Err(Error::bad(
            "tenant role backfill requires a bounded migration batch",
        ));
    }
    for tenant in tenants {
        let pool: BTreeSet<String> = sqlx::query_scalar("SELECT p.code FROM platform_iam.tenant_permissions tp JOIN platform_iam.flare_iam_permissions p ON p.id=tp.permission_id WHERE tp.tenant_id=$1")
            .bind(&tenant).fetch_all(&mut **fenced.transaction()).await.map_err(|_| Error::Unavailable)?.into_iter().collect();
        if ensure_roles(fenced.transaction(), &tenant, rules, &facts, &pool).await? {
            fenced.binding_changed();
        }
    }
    Ok(())
}

/// Uncommitted initialization and retained IAM source seal. Not authorization,
/// not a credential delivery value and not proof of an outer COMMIT.
#[must_use = "retain through all owner publication tails and verify before COMMIT"]
pub struct ProvisionedTenantStaff {
    tenant: String,
    origin: Value,
    snapshot: Value,
    administrators: Vec<TenantAdminUserDto>,
}
impl ProvisionedTenantStaff {
    pub fn administrators(&self) -> &[TenantAdminUserDto] {
        &self.administrators
    }
    pub async fn verify_in_tx(&self, tx: &mut Transaction<'_, Postgres>) -> Result<()> {
        if origin(tx).await? != self.origin {
            return Err(Error::Conflict(
                "tenant IAM source belongs to another transaction".into(),
            ));
        }
        if snapshot(tx, &self.tenant).await? != self.snapshot {
            return Err(Error::Conflict(
                "tenant IAM source changed after initialization".into(),
            ));
        }
        Ok(())
    }
}
async fn origin(tx: &mut Transaction<'_, Postgres>) -> Result<Value> {
    let (rc, stamp): (bool, Value) = sqlx::query_as("SELECT current_setting('transaction_isolation')='read committed',
        jsonb_build_object('db',(SELECT oid::text FROM pg_database WHERE datname=current_database()),
        'server',pg_postmaster_start_time()::text,'pid',pg_backend_pid(),'xid',pg_current_xact_id()::text)")
        .fetch_one(&mut **tx).await.map_err(|_| Error::Unavailable)?;
    if !rc {
        return Err(Error::Conflict(
            "tenant initialization requires READ COMMITTED".into(),
        ));
    }
    Ok(stamp)
}
async fn snapshot(tx: &mut Transaction<'_, Postgres>, tenant: &str) -> Result<Value> {
    sqlx::query_scalar("SELECT jsonb_build_object(
        'roles',COALESCE((SELECT jsonb_agg(to_jsonb(r) ORDER BY id) FROM platform_iam.flare_iam_roles r WHERE tenant_id=$1),'[]'::jsonb),
        'grants',COALESCE((SELECT jsonb_agg(to_jsonb(g) ORDER BY role_id,permission_id) FROM platform_iam.flare_iam_role_permissions g JOIN platform_iam.flare_iam_roles r ON r.id=g.role_id WHERE r.tenant_id=$1),'[]'::jsonb),
        'pool',COALESCE((SELECT jsonb_agg(to_jsonb(p) ORDER BY permission_id) FROM platform_iam.tenant_permissions p WHERE tenant_id=$1),'[]'::jsonb),
        'staff',COALESCE((SELECT jsonb_agg(to_jsonb(e) ORDER BY id) FROM platform_iam.flare_iam_employees e WHERE tenant_id=$1),'[]'::jsonb),
        'bindings',COALESCE((SELECT jsonb_agg(to_jsonb(b) ORDER BY id) FROM platform_iam.role_bindings b WHERE scope_type='tenant' AND scope_id=$1),'[]'::jsonb))")
        .bind(tenant).fetch_one(&mut **tx).await.map_err(|_| Error::Unavailable)
}

pub struct TenantProvisioner;
/// Idempotent creation replay only. Hash remains inside IAM and is never
/// returned to the caller or included in a request fingerprint.
pub async fn owner_password_matches(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    password: &str,
) -> Result<bool> {
    let hash: Option<String> = sqlx::query_scalar(
        "SELECT password_hash FROM platform_iam.flare_iam_employees WHERE id=$1",
    )
    .bind(owner)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| Error::Unavailable)?;
    match hash {
        Some(hash) => Ok(
            crate::application::handlers::command::crypto::verify_password(password, &hash).await,
        ),
        None => Ok(false),
    }
}
impl TenantProvisioner {
    /// Fresh Catalog parent must already be inserted/locked in this same TX.
    /// The first account is Owner, not a user-selected role. Preparation is data;
    /// only the verified application command may enter this internal composer.
    pub async fn provision_in_tx(
        fenced: &mut RoleBundleTransaction<'_, '_>,
        catalog: &PermissionCatalog,
        tenant: &str,
        admin: Option<PreparedTenantInitialAdmin>,
    ) -> Result<ProvisionedTenantStaff> {
        BindingScope::tenant(tenant).map_err(|_| Error::bad("invalid tenant identity"))?;
        let origin = origin(fenced.transaction()).await?;
        if let Some(a) = &admin {
            BindingScope::tenant(&a.id)
                .map_err(|_| Error::bad("invalid initial staff identity"))?;
            if a.username.trim() != a.username
                || a.username.is_empty()
                || a.password_hash.is_empty()
                || !a.attrs.is_object()
                || a.role_code != "tenant_owner"
            {
                return Err(Error::bad("invalid prepared initial owner"));
            }
        }
        // The Catalog creator retains its own INSERT/row lock. The cross-owner
        // read model grants SELECT only; IAM must not lock/update a Catalog view.
        let parent: Option<bool> =
            sqlx::query_scalar("SELECT is_active FROM platform_catalog_read.tenants WHERE id=$1")
                .bind(tenant)
                .fetch_optional(&mut **fenced.transaction())
                .await
                .map_err(|_| Error::Unavailable)?;
        if parent != Some(true) {
            return Err(Error::Conflict("active tenant parent required".into()));
        }
        let occupied: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.flare_iam_roles WHERE tenant_id=$1)
            OR EXISTS(SELECT 1 FROM platform_iam.flare_iam_employees WHERE tenant_id=$1)
            OR EXISTS(SELECT 1 FROM platform_iam.tenant_permissions WHERE tenant_id=$1)
            OR EXISTS(SELECT 1 FROM platform_iam.role_bindings WHERE scope_type='tenant' AND scope_id=$1)")
            .bind(tenant).fetch_one(&mut **fenced.transaction()).await.map_err(|_| Error::Unavailable)?;
        if occupied {
            return Err(Error::Conflict(
                "tenant IAM must be fresh; initialization is not repair".into(),
            ));
        }
        let (rules, facts) = (
            catalog.builtin_roles(),
            facts(fenced.transaction(), catalog).await?,
        );
        let pool: BTreeSet<String> = facts
            .iter()
            .filter(|(code, fact)| {
                !fact.platform_only
                    && !crate::domain::aggregate::rbac::tenant_permission_pool_forbidden_code(code)
            })
            .map(|(code, _)| code.clone())
            .collect();
        sqlx::query(
            "INSERT INTO platform_iam.tenant_permissions(tenant_id,permission_id)
            SELECT $1,id FROM platform_iam.flare_iam_permissions WHERE code=ANY($2::text[])",
        )
        .bind(tenant)
        .bind(pool.iter().cloned().collect::<Vec<_>>())
        .execute(&mut **fenced.transaction())
        .await
        .map_err(|_| Error::Unavailable)?;
        ensure_roles(fenced.transaction(), tenant, rules, &facts, &pool).await?;
        let mut administrators = Vec::new();
        if let Some(a) = admin {
            sqlx::query("INSERT INTO platform_iam.flare_iam_employees(id,tenant_id,username,password_hash,display_name,phone,email,attrs,is_active)
                VALUES($1,$2,$3,$4,$5,$6,$7,$8,true)")
                .bind(&a.id).bind(tenant).bind(&a.username).bind(&a.password_hash).bind(&a.display_name)
                .bind(&a.phone).bind(&a.email).bind(&a.attrs).execute(&mut **fenced.transaction()).await.map_err(|_| Error::Unavailable)?;
            let r = sqlx::query("SELECT id,code,name FROM platform_iam.flare_iam_roles WHERE tenant_id=$1 AND builtin_key='tenant_owner'")
                .bind(tenant).fetch_one(&mut **fenced.transaction()).await.map_err(|_| Error::Unavailable)?;
            sqlx::query("INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) VALUES($1,$2,'tenant',$3)")
                .bind(&a.id).bind(r.get::<String,_>("id")).bind(tenant).execute(&mut **fenced.transaction()).await.map_err(|_| Error::Unavailable)?;
            administrators.push(TenantAdminUserDto {
                user_sub: a.id,
                username: Some(a.username),
                display_name: Some(a.display_name),
                role_code: Some(r.get("code")),
                role_name: Some(r.get("name")),
                source: "role_binding".into(),
                is_active: Some(true),
            });
        }
        let snapshot = snapshot(fenced.transaction(), tenant).await?;
        fenced.binding_changed();
        Ok(ProvisionedTenantStaff {
            tenant: tenant.into(),
            origin,
            snapshot,
            administrators,
        })
    }
}
