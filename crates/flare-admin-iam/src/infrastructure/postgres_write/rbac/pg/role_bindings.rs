//! Target staff binding store. Explicit caller-owned, publisher-fenced UOW only.
//! Exact permission grants only; navigation hierarchy never grants authority.
use crate::domain::aggregate::rbac::permission_catalog::PermissionCatalog;
use crate::domain::aggregate::rbac::role_binding::BindingScope;
use crate::domain::ports::IamHost;
use crate::domain::{
    Actor, aggregate::staff_authority::StaffAuthority, credential_change_required,
};
use crate::infrastructure::postgres_write::role_bundle::{
    Bundle, IamKeys, MAX_PERMISSIONS_PER_ROLE, RoleBundleTransaction,
};
use flare_admin_kernel::{Error, InTx, Result, resources};
use serde::Deserialize;
use sqlx::{Postgres, Row, Transaction};
use std::collections::{BTreeMap, BTreeSet};

const MANAGE_BINDINGS: &str = "admin:rbac:employees:assign_roles:manage";

/// The staff member's fresh scoped identity and effective codes. Catalog projects approved
/// installation defaults or a reviewed role policy, scoped to its application. Reviewed
/// policies replace defaults and fail closed when the signed manifest changes. Platform
/// roles hold no plugin grants. The same projection compiles the gateway RoleBundle;
/// a managed role also carries a marker that forbids raw Core plugin administration.
pub async fn staff_authority(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    scope: &BindingScope,
) -> Result<StaffAuthority> {
    staff_authorities(tx, &[subject], scope)
        .await?
        .remove(subject)
        .ok_or(Error::Unauthorized)
}

async fn staff_authorities(
    tx: &mut Transaction<'_, Postgres>,
    subjects: &[&str],
    scope: &BindingScope,
) -> Result<BTreeMap<String, StaffAuthority>> {
    let rows: Vec<(String, serde_json::Value)> = sqlx::query_as(
        "WITH clock AS MATERIALIZED(SELECT public.ms_now() AS now_ms),
         person AS MATERIALIZED(SELECT e.* FROM platform_iam.flare_iam_employees e WHERE e.id=ANY($1::text[]) AND e.is_active
           AND (($2='platform' AND e.tenant_id IS NULL) OR ($2='tenant' AND
             (e.tenant_id=$3 OR (e.tenant_id IS NULL AND EXISTS(SELECT 1 FROM platform_iam.role_bindings b
               WHERE b.subject_id=e.id AND b.scope_type='tenant' AND b.scope_id=$3
                 AND (b.expires_at IS NULL OR b.expires_at>(SELECT now_ms FROM clock)))))
             AND EXISTS(SELECT 1 FROM platform_catalog_read.tenants t WHERE t.id=$3 AND t.is_active))))
         SELECT p.id,(WITH bound AS MATERIALIZED(SELECT r.id,r.builtin_key,b.expires_at FROM platform_iam.role_bindings b
           JOIN platform_iam.flare_iam_roles r ON r.id=b.role_id
           WHERE b.subject_id=p.id AND b.scope_type=$2 AND b.scope_id=$3
             AND (b.expires_at IS NULL OR b.expires_at>(SELECT now_ms FROM clock))
             AND r.scope_type=b.scope_type AND r.tenant_id IS NOT DISTINCT FROM NULLIF(b.scope_id,'')),
         eff AS (SELECT DISTINCT p.code FROM bound b
           JOIN platform_iam.flare_iam_role_permissions rp ON rp.role_id=b.id
           JOIN platform_iam.flare_iam_permissions p ON p.id=rp.permission_id
           WHERE $2='platform' OR EXISTS(SELECT 1 FROM platform_iam.tenant_permissions tp
             WHERE tp.tenant_id=$3 AND tp.permission_id=p.id))
         SELECT jsonb_build_object('username',p.username,'tenant_id',NULLIF($3,''),
           'now_ms',(SELECT now_ms FROM clock),
           'resource_ids','[]'::jsonb,
           'role_ids',COALESCE((SELECT jsonb_agg(id ORDER BY id) FROM bound),'[]'::jsonb),
           'permissions',COALESCE((SELECT jsonb_agg(code ORDER BY code) FROM eff),'[]'::jsonb),
           'builtin_keys',COALESCE((SELECT jsonb_agg(DISTINCT builtin_key) FROM bound WHERE builtin_key IS NOT NULL),'[]'::jsonb),
           'earliest_expiry_ms',(SELECT min(expires_at) FROM bound),
           'permission_version',COALESCE((SELECT version FROM platform_iam.flare_role_bundle_state WHERE singleton=1),0),
           'must_change_password',COALESCE(p.attrs->'must_change_password','false'::jsonb)<>'false'::jsonb)
         ) FROM person p")
        .bind(subjects).bind(scope.kind()).bind(scope.id()).fetch_all(&mut **tx).await
        .map_err(|_| Error::Unavailable)?;
    rows.into_iter()
        .map(|(id, value)| {
            let authority: StaffAuthority =
                serde_json::from_value(value).map_err(|_| Error::Unavailable)?;
            if authority.role_ids.len() > 128 {
                return Err(Error::bad("staff role count exceeds token contract"));
            }
            Ok((id, authority))
        })
        .collect()
}

/// Complete a scoped grant with the same validated host data as a session.
pub async fn extended_authority(
    tx: &mut Transaction<'_, Postgres>,
    host: &IamHost,
    subject: &str,
    scope: &BindingScope,
) -> Result<StaffAuthority> {
    extended_authorities(tx, host, &[subject], scope)
        .await?
        .remove(subject)
        .ok_or(Error::Unauthorized)
}

pub(crate) async fn extended_authorities(
    tx: &mut Transaction<'_, Postgres>,
    host: &IamHost,
    subjects: &[&str],
    scope: &BindingScope,
) -> Result<BTreeMap<String, StaffAuthority>> {
    let mut authorities = staff_authorities(tx, subjects, scope).await?;
    if let BindingScope::Tenant(tenant) = scope
        && !authorities.is_empty()
    {
        let mut tx = InTx::of(tx);
        let resources = resources::owned_by(host.resources.as_ref(), &mut tx, tenant).await?;
        let role_ids: Vec<String> = authorities
            .values()
            .flat_map(|authority| authority.role_ids.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let extra = host_grants(host, &mut tx, tenant, &role_ids).await?;
        for authority in authorities.values_mut() {
            authority.resource_ids = resources.clone();
            for role in &authority.role_ids {
                if let Some(codes) = extra.get(role) {
                    authority.permissions.extend(codes.iter().cloned());
                }
            }
        }
    }
    Ok(authorities)
}

/// Preserve the IAM row lock inside a caller's role-bundle transaction.
pub async fn lock_tenant_role(
    tx: &mut Transaction<'_, Postgres>,
    role: &str,
    tenant: &str,
) -> Result<Option<Option<String>>> {
    sqlx::query_scalar("SELECT builtin_key FROM platform_iam.flare_iam_roles WHERE id=$1 AND scope_type='tenant' AND tenant_id=$2 FOR SHARE")
        .bind(role).bind(tenant).fetch_optional(&mut **tx).await.map_err(|_| Error::Unavailable)
}

pub async fn revoke_role_access_tokens(
    tx: &mut Transaction<'_, Postgres>,
    role: &str,
) -> Result<()> {
    sqlx::query("INSERT INTO platform_iam.flare_auth_session_revocations(jti,expires_at) SELECT s.access_jti,s.access_expires_at FROM platform_iam.flare_auth_refresh_sessions s JOIN platform_iam.role_bindings b ON b.subject_id=s.user_id WHERE b.role_id=$1 AND s.revoked_at IS NULL AND s.access_expires_at>public.ms_now() ON CONFLICT DO NOTHING")
        .bind(role).execute(&mut **tx).await.map_err(|_| Error::Unavailable)?;
    Ok(())
}

/// Revokes ACCESS JTIs, not refresh families. The same caller must persist a
/// RoleBundle intent before COMMIT. Idempotent/no-change commands do not revoke.
async fn revoke_access(tx: &mut Transaction<'_, Postgres>, subject: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO platform_iam.flare_auth_session_revocations(jti,expires_at)
        SELECT access_jti,access_expires_at FROM platform_iam.flare_auth_refresh_sessions
        WHERE user_id=$1 AND revoked_at IS NULL AND access_expires_at>public.ms_now()
        ON CONFLICT DO NOTHING",
    )
    .bind(subject)
    .execute(&mut **tx)
    .await
    .map_err(|_| Error::Unavailable)?;
    Ok(())
}

/// Application-directory changes require fresh scoped JWTs. Caller holds the
/// shared publisher fence and must persist its RoleBundle before COMMIT.
pub async fn revoke_tenant_access(tx: &mut Transaction<'_, Postgres>, tenant: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO platform_iam.flare_auth_session_revocations(jti,expires_at)
        SELECT s.access_jti,s.access_expires_at FROM platform_iam.flare_auth_refresh_sessions s
        JOIN platform_iam.flare_iam_employees e ON e.id=s.user_id
        WHERE (e.tenant_id=$1 OR s.scope_tenant_id=$1) AND s.revoked_at IS NULL
          AND s.access_expires_at>public.ms_now() ON CONFLICT DO NOTHING",
    )
    .bind(tenant)
    .execute(&mut **tx)
    .await
    .map_err(|_| Error::Unavailable)?;
    Ok(())
}

/// Owner-defined live permission check for composing resource/credential UOWs.
/// Subject identity is verified by transport; a display role never grants access.
pub async fn require_resource_permission(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    acting_tenant: Option<&str>,
    tenant: &str,
    permission: &str,
) -> Result<()> {
    if acting_tenant.is_some_and(|scope| scope != tenant) {
        return Err(Error::Forbidden);
    }
    let scope = acting_tenant
        .map(BindingScope::tenant)
        .transpose()
        .map_err(|_| Error::Forbidden)?
        .unwrap_or(BindingScope::Platform);
    let authority = staff_authority(tx, subject, &scope).await?;
    if authority.must_change_password || !authority.permissions.contains(permission) {
        return Err(Error::Forbidden);
    }
    Ok(())
}

struct AuthorizedTarget {
    builtin: Option<String>,
    /// Platform administrators govern initial grants explicitly. Every other
    /// issuer must delegate only authority they currently hold themselves.
    delegator: Option<StaffAuthority>,
}

async fn authorize_target(
    fenced: &mut RoleBundleTransaction<'_, '_>,
    actor: &Actor,
    scope: &BindingScope,
    subject: &str,
    role: &str,
) -> Result<AuthorizedTarget> {
    let actor_scope = actor
        .tenant_id
        .as_deref()
        .map(BindingScope::tenant)
        .transpose()
        .map_err(|_| Error::Forbidden)?
        .unwrap_or(BindingScope::Platform);
    // Stable lock order for actor/recipient, even self-change. Platform publisher
    // fence precedes these row locks; serialized password/revocation writes cannot
    // miss our access-JTI sweep. Transport must supply a VERIFIED actor, not a DTO.
    let people = sqlx::query(
        "SELECT id,tenant_id,attrs,is_active FROM platform_iam.flare_iam_employees
        WHERE id=ANY($1::text[]) ORDER BY id FOR UPDATE",
    )
    .bind([actor.id.as_str(), subject])
    .fetch_all(&mut **fenced.transaction())
    .await
    .map_err(|_| Error::Unavailable)?;
    let actor_row = people
        .iter()
        .find(|r| r.get::<String, _>("id") == actor.id)
        .ok_or(Error::Unauthorized)?;
    if !actor_row.get::<bool, _>("is_active") || credential_change_required(&actor_row.get("attrs"))
    {
        return Err(Error::Forbidden);
    }
    let recipient = people
        .iter()
        .find(|r| r.get::<String, _>("id") == subject)
        .ok_or(Error::NotFound)?;
    let role_row=sqlx::query("SELECT scope_type,tenant_id,builtin_key FROM platform_iam.flare_iam_roles WHERE id=$1 FOR SHARE")
        .bind(role).fetch_optional(&mut **fenced.transaction()).await.map_err(|_|Error::Unavailable)?.ok_or(Error::NotFound)?;
    let role_tenant: Option<String> = role_row.get("tenant_id");
    let subject_tenant: Option<String> = recipient.get("tenant_id");
    scope
        .validate_target(
            &role_row.get::<String, _>("scope_type"),
            role_tenant.as_deref(),
            subject_tenant.as_deref(),
        )
        .map_err(|_| Error::Forbidden)?;
    if let BindingScope::Tenant(tenant) = &actor_scope
        && (scope != &actor_scope || subject_tenant.as_deref() != Some(tenant))
    {
        return Err(Error::Forbidden);
    }
    let authority = staff_authority(fenced.transaction(), &actor.id, &actor_scope).await?;
    if !authority.permissions.contains(MANAGE_BINDINGS) {
        return Err(Error::Forbidden);
    }
    let platform_admin =
        authority.builtin_keys.contains("platform_admin") && actor_scope == BindingScope::Platform;
    let target_builtin: Option<String> = role_row.get("builtin_key");
    if matches!(
        target_builtin.as_deref(),
        Some("platform_admin" | "tenant_owner")
    ) && !platform_admin
        && !authority.builtin_keys.contains("tenant_owner")
    {
        return Err(Error::Forbidden);
    }
    Ok(AuthorizedTarget {
        builtin: target_builtin,
        delegator: (!platform_admin).then_some(authority),
    })
}

/// The effective views deliberately hide disabled/revoked installations and
/// stale policies. That must not turn their saved grants into an empty role at
/// assignment time: re-enabling the installation would then expand the new
/// recipient's authority without another delegation check. Compare potential
/// explicit resources AND builtin defaults to the current projection first.
async fn require_delegable_role(
    fenced: &mut RoleBundleTransaction<'_, 'static>,
    host: &IamHost,
    role: &str,
    authority: &StaffAuthority,
) -> Result<()> {
    host.grants
        .check_assignable(&mut InTx::of(fenced.transaction()), role, authority)
        .await?;
    // No delegated expansion through custom roles. Explicit platform-admin
    // governance is preserved; other managers cannot mint a stronger role.
    let codes: Vec<String> = sqlx::query_scalar(
        "SELECT p.code FROM platform_iam.flare_iam_role_permissions rp
            JOIN platform_iam.flare_iam_permissions p ON p.id=rp.permission_id WHERE rp.role_id=$1",
    )
    .bind(role)
    .fetch_all(&mut **fenced.transaction())
    .await
    .map_err(|_| Error::Unavailable)?;
    if codes.iter().any(|c| !authority.permissions.contains(c)) {
        return Err(Error::Forbidden);
    }
    Ok(())
}

pub async fn grant(
    fenced: &mut RoleBundleTransaction<'_, 'static>,
    host: &IamHost,
    actor: &Actor,
    scope: &BindingScope,
    subject: &str,
    role: &str,
    expires_at: Option<i64>,
) -> Result<bool> {
    let target = authorize_target(fenced, actor, scope, subject, role).await?;
    let active: bool =
        sqlx::query_scalar("SELECT is_active FROM platform_iam.flare_iam_employees WHERE id=$1")
            .bind(subject)
            .fetch_one(&mut **fenced.transaction())
            .await
            .map_err(|_| Error::Unavailable)?;
    if !active {
        return Err(Error::Forbidden);
    }
    if matches!(
        target.builtin.as_deref(),
        Some("tenant_owner" | "platform_admin")
    ) && expires_at.is_some()
    {
        return Err(Error::bad("owner/administrator binding must not expire"));
    }
    let now: i64 = sqlx::query_scalar("SELECT public.ms_now()")
        .fetch_one(&mut **fenced.transaction())
        .await
        .map_err(|_| Error::Unavailable)?;
    if expires_at.is_some_and(|at| at <= now) {
        return Err(Error::bad("binding expiry must be in the future"));
    }
    let existing: Option<(Option<i64>,)> = sqlx::query_as(
        "SELECT expires_at FROM platform_iam.role_bindings
        WHERE subject_id=$1 AND role_id=$2 AND scope_type=$3 AND scope_id=$4 FOR UPDATE",
    )
    .bind(subject)
    .bind(role)
    .bind(scope.kind())
    .bind(scope.id())
    .fetch_optional(&mut **fenced.transaction())
    .await
    .map_err(|_| Error::Unavailable)?;
    if existing.is_some_and(|(expiry,)| expiry == expires_at) {
        return Ok(false);
    }
    // A no-change confirmation above and revocation never add authority. New
    // bindings and expiry extensions/replacements must prove the whole role,
    // including grants temporarily hidden by installation state.
    let expands = match existing {
        None => true,
        Some((None,)) => false,
        Some((Some(old),)) => expires_at.is_none_or(|new| new > old),
    };
    if expands && let Some(authority) = &target.delegator {
        require_delegable_role(fenced, host, role, authority).await?;
    }
    if existing.is_none_or(|(expiry,)| expiry.is_some_and(|at| at <= now)) {
        let live: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM platform_iam.role_bindings
            WHERE subject_id=$1 AND scope_type=$2 AND scope_id=$3
              AND (expires_at IS NULL OR expires_at>$4)",
        )
        .bind(subject)
        .bind(scope.kind())
        .bind(scope.id())
        .bind(now)
        .fetch_one(&mut **fenced.transaction())
        .await
        .map_err(|_| Error::Unavailable)?;
        if live >= 128 {
            return Err(Error::bad("staff role count exceeds token contract"));
        }
    }
    let changed=sqlx::query("INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id,expires_at,created_by)
        VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(subject_id,role_id,scope_type,scope_id)
        DO UPDATE SET expires_at=EXCLUDED.expires_at WHERE platform_iam.role_bindings.expires_at IS DISTINCT FROM EXCLUDED.expires_at")
        .bind(subject).bind(role).bind(scope.kind()).bind(scope.id()).bind(expires_at).bind(&actor.id)
        .execute(&mut **fenced.transaction()).await.map_err(|_|Error::Unavailable)?.rows_affected()>0;
    if changed {
        revoke_access(fenced.transaction(), subject).await?;
        fenced.binding_changed();
    }
    Ok(changed)
}

pub async fn revoke(
    fenced: &mut RoleBundleTransaction<'_, '_>,
    actor: &Actor,
    scope: &BindingScope,
    subject: &str,
    role: &str,
) -> Result<bool> {
    let _ = authorize_target(fenced, actor, scope, subject, role).await?;
    let last_owner:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.flare_iam_roles r
        JOIN platform_iam.role_bindings b ON b.role_id=r.id AND b.subject_id=$2
        JOIN platform_iam.flare_iam_employees subject ON subject.id=b.subject_id AND subject.is_active
        WHERE r.id=$1 AND r.builtin_key IN ('tenant_owner','platform_admin') AND (b.expires_at IS NULL OR b.expires_at>public.ms_now())
          AND NOT EXISTS(SELECT 1 FROM platform_iam.role_bindings other JOIN platform_iam.flare_iam_employees e ON e.id=other.subject_id
            WHERE other.role_id=r.id AND other.subject_id<>$2 AND e.is_active
              AND (other.expires_at IS NULL OR other.expires_at>public.ms_now())))")
        .bind(role).bind(subject).fetch_one(&mut **fenced.transaction()).await.map_err(|_|Error::Unavailable)?;
    if last_owner {
        return Err(Error::Conflict(
            "last privileged role binding cannot be removed".into(),
        ));
    }
    let changed=sqlx::query("DELETE FROM platform_iam.role_bindings WHERE subject_id=$1 AND role_id=$2 AND scope_type=$3 AND scope_id=$4")
        .bind(subject).bind(role).bind(scope.kind()).bind(scope.id()).execute(&mut **fenced.transaction()).await.map_err(|_|Error::Unavailable)?.rows_affected()>0;
    if changed {
        revoke_access(fenced.transaction(), subject).await?;
        fenced.binding_changed();
    }
    Ok(changed)
}

/// Default grants for NEW target-model platform/owner/viewer roles only. Existing
/// tenant_admin/im_* grants survive untouched. Called by the one-shot migrator or
/// the future TenantProvisioner in its fenced UOW, never a runtime auto-repair.
pub async fn seed_new_defaults(
    fenced: &mut RoleBundleTransaction<'_, '_>,
    catalog: &PermissionCatalog,
) -> Result<()> {
    // The fresh initial model has no prototype role INSERTs. Explicit bootstrap
    // owns this publisher-fenced transaction; create code-owned platform roles
    // here, without a fixed employee ID, automatic login or implicit binding.
    // Built-in roles come from the catalog sync, which must have run first.
    if !super::permission_catalog::builtin_roles_match(fenced.transaction(), catalog)
        .await
        .map_err(|_| Error::Unavailable)?
    {
        return Err(Error::Conflict(
            "built-in roles differ from the catalog; run the permission catalog sync first".into(),
        ));
    }
    let rules = catalog.builtin_roles();
    create_platform_roles(fenced, catalog).await?;
    super::tenant_provisioner::complete_existing_roles(fenced, catalog).await?;
    let codes: Vec<String> =
        sqlx::query_scalar("SELECT code FROM platform_iam.flare_iam_permissions ORDER BY code")
            .fetch_all(&mut **fenced.transaction())
            .await
            .map_err(|_| Error::Unavailable)?;
    let facts = catalog.facts_for_codes(codes);
    let roles=sqlx::query("SELECT id,tenant_id,builtin_key FROM platform_iam.flare_iam_roles
        WHERE builtin_key IS NOT NULL AND (scope_type='platform' OR builtin_key IN ('tenant_owner','viewer')) ORDER BY id FOR UPDATE")
        .fetch_all(&mut **fenced.transaction()).await.map_err(|_|Error::Unavailable)?;
    for role in roles {
        let id: String = role.get("id");
        let tenant: Option<String> = role.get("tenant_id");
        let key: String = role.get("builtin_key");
        let pool: BTreeSet<String> = if let Some(tenant) = tenant {
            sqlx::query_scalar("SELECT p.code FROM platform_iam.tenant_permissions tp
            JOIN platform_iam.flare_iam_permissions p ON p.id=tp.permission_id WHERE tp.tenant_id=$1")
            .bind(tenant).fetch_all(&mut **fenced.transaction()).await.map_err(|_|Error::Unavailable)?.into_iter().collect()
        } else {
            BTreeSet::new()
        };
        let selected: Vec<_> = rules
            .select(&key, &facts, &pool)
            .map_err(|_| Error::Unavailable)?
            .into_iter()
            .collect();
        sqlx::query("INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id)
            SELECT $1,id FROM platform_iam.flare_iam_permissions WHERE code=ANY($2::text[]) ON CONFLICT DO NOTHING")
            .bind(&id).bind(selected).execute(&mut **fenced.transaction()).await.map_err(|_|Error::Unavailable)?;
    }
    Ok(())
}

/// Creates the catalog's platform built-in roles that have no row yet, without grants, and
/// returns their keys. A custom platform role already holding such a code is not adopted.
async fn create_platform_roles(
    fenced: &mut RoleBundleTransaction<'_, '_>,
    catalog: &PermissionCatalog,
) -> Result<BTreeSet<String>> {
    let mut created = BTreeSet::new();
    for rule in catalog.builtin_roles().rules().filter(|rule| {
        rule.scope_type == crate::domain::aggregate::rbac::builtin_roles::ScopeType::Platform
    }) {
        let present:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.flare_iam_roles WHERE scope_type='platform' AND builtin_key=$1)")
            .bind(&rule.key).fetch_one(&mut **fenced.transaction()).await.map_err(|_|Error::Unavailable)?;
        if present {
            continue;
        }
        let collision:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.flare_iam_roles WHERE scope_type='platform' AND lower(btrim(code))=$1)")
            .bind(&rule.key).fetch_one(&mut **fenced.transaction()).await.map_err(|_|Error::Unavailable)?;
        if collision {
            return Err(Error::Conflict(
                "builtin platform role code requires explicit resolution".into(),
            ));
        }
        sqlx::query("INSERT INTO platform_iam.flare_iam_roles(scope_type,code,name,builtin_key) VALUES('platform',$1,$2,$1)")
            .bind(&rule.key).bind(&rule.name).execute(&mut **fenced.transaction()).await.map_err(|_|Error::Unavailable)?;
        created.insert(rule.key.clone());
    }
    Ok(created)
}

/// What a newer catalog brings to a platform whose built-in roles were already seeded, inside the
/// catalog synchronization that added `added` to the directory. A platform built-in role the
/// catalog adds is created with its default grants. One that exists gains only the added codes its
/// rule selects: codes it already knew keep whatever an administrator made of them. Tenant
/// built-in roles follow their tenant's pool and are not touched. A platform that never seeded its
/// built-in roles is left to `seed_new_defaults`. The periodic RoleBundle publication carries
/// the change to sessions.
pub(crate) async fn extend_platform_defaults(
    fenced: &mut RoleBundleTransaction<'_, '_>,
    catalog: &PermissionCatalog,
    added: &[String],
) -> Result<()> {
    let seeded: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM platform_iam.flare_iam_roles
         WHERE scope_type='platform' AND builtin_key IS NOT NULL)",
    )
    .fetch_one(&mut **fenced.transaction())
    .await
    .map_err(|_| Error::Unavailable)?;
    if !seeded {
        return Ok(());
    }
    let created = create_platform_roles(fenced, catalog).await?;
    if created.is_empty() && added.is_empty() {
        return Ok(());
    }
    let added: BTreeSet<&str> = added.iter().map(String::as_str).collect();
    let codes: Vec<String> =
        sqlx::query_scalar("SELECT code FROM platform_iam.flare_iam_permissions ORDER BY code")
            .fetch_all(&mut **fenced.transaction())
            .await
            .map_err(|_| Error::Unavailable)?;
    let facts = catalog.facts_for_codes(codes);
    let roles: Vec<(String, String)> = sqlx::query_as(
        "SELECT id,builtin_key FROM platform_iam.flare_iam_roles
         WHERE scope_type='platform' AND builtin_key IS NOT NULL ORDER BY id FOR UPDATE",
    )
    .fetch_all(&mut **fenced.transaction())
    .await
    .map_err(|_| Error::Unavailable)?;
    for (id, key) in roles {
        let new_role = created.contains(&key);
        let granted: Vec<String> = catalog
            .builtin_roles()
            .select(&key, &facts, &BTreeSet::new())
            .map_err(|_| Error::Unavailable)?
            .into_iter()
            .filter(|code| new_role || added.contains(code.as_str()))
            .collect();
        if granted.is_empty() {
            continue;
        }
        sqlx::query("INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id)
            SELECT $1,id FROM platform_iam.flare_iam_permissions WHERE code=ANY($2::text[]) ON CONFLICT DO NOTHING")
            .bind(&id).bind(granted).execute(&mut **fenced.transaction()).await.map_err(|_|Error::Unavailable)?;
        fenced.binding_changed();
    }
    Ok(())
}

#[derive(Deserialize)]
struct Grant {
    id: String,
    scope_type: String,
    scope_id: String,
    code: String,
    /// Directory codes, at most `MAX_PERMISSIONS_PER_ROLE` (one more read to detect overflow).
    permissions: Vec<String>,
}
#[derive(Deserialize)]
struct Snapshot {
    roles: Vec<Grant>,
    revoked: Vec<String>,
}

/// Single statement-consistent compiled snapshot; at least one active subject
/// and unexpired binding. The shared wire contract keeps REAL role row IDs.
///
/// A tenant role's permissions are its directory codes merged with the codes the host grants it
/// (`IamHost::grants`), so the content hash, and the version, follow a host grant change. Platform
/// roles hold directory codes only. A role over the receiver's per-role bound fails the
/// compilation, nothing is cut off; a host code that is not an extension code fails it too.
pub(crate) async fn compile_bundle(
    tx: &mut Transaction<'_, Postgres>,
    host: &IamHost,
    keys: &IamKeys,
) -> Result<Bundle> {
    let value:serde_json::Value=sqlx::query_scalar("WITH clock AS MATERIALIZED(SELECT public.ms_now() AS now_ms),
        active_roles AS MATERIALIZED(SELECT r.* FROM platform_iam.flare_iam_roles r WHERE EXISTS(
          SELECT 1 FROM platform_iam.role_bindings b JOIN platform_iam.flare_iam_employees e ON e.id=b.subject_id
          WHERE b.role_id=r.id AND e.is_active AND b.scope_type=r.scope_type
            AND (r.scope_type='platform' OR EXISTS(SELECT 1 FROM platform_catalog_read.tenants t WHERE t.id=r.tenant_id AND t.is_active))
            AND b.scope_id=COALESCE(r.tenant_id,'') AND (b.expires_at IS NULL OR b.expires_at>(SELECT now_ms FROM clock)))
          ORDER BY r.id LIMIT 4097)
        SELECT jsonb_build_object('roles',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',r.id,'scope_type',r.scope_type,
             'scope_id',COALESCE(r.tenant_id,''),'code',r.code,'permissions',COALESCE((SELECT jsonb_agg(code ORDER BY code COLLATE \"C\") FROM
               (SELECT DISTINCT p.code COLLATE \"C\" AS code FROM platform_iam.flare_iam_role_permissions rp
                 JOIN platform_iam.flare_iam_permissions p ON p.id=rp.permission_id WHERE rp.role_id=r.id
                 AND (r.scope_type='platform' OR EXISTS(SELECT 1 FROM platform_iam.tenant_permissions tp
                   WHERE tp.tenant_id=r.tenant_id AND tp.permission_id=p.id)) ORDER BY code LIMIT $1) granted),'[]'::jsonb))
             ORDER BY r.id) FROM active_roles r),'[]'::jsonb),
          'revoked',COALESCE((SELECT jsonb_agg(jti ORDER BY jti) FROM (SELECT jti FROM platform_iam.flare_auth_session_revocations
             WHERE expires_at>(SELECT now_ms FROM clock) ORDER BY jti LIMIT 4097) v),'[]'::jsonb))")
        .bind(MAX_PERMISSIONS_PER_ROLE as i64 + 1)
        .fetch_one(&mut **tx).await.map_err(|_|Error::Unavailable)?;
    let snapshot: Snapshot = serde_json::from_value(value).map_err(|_| Error::Unavailable)?;
    if snapshot.revoked.len() > 4096 {
        return Err(Error::bad("RoleBundle snapshot exceeds limits"));
    }
    // One host call per tenant, over that tenant's active roles.
    let mut tenants: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for r in snapshot.roles.iter().filter(|r| r.scope_type == "tenant") {
        tenants.entry(&r.scope_id).or_default().push(r.id.clone());
    }
    let mut extra: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (tenant, ids) in tenants {
        extra.extend(host_grants(host, &mut InTx::of(tx), tenant, &ids).await?);
    }
    let mut roles = Vec::with_capacity(snapshot.roles.len());
    for mut r in snapshot.roles {
        // Byte order in Rust for every role, with or without host codes, so the hash never
        // depends on the database collation.
        r.permissions = r
            .permissions
            .into_iter()
            .chain(extra.remove(&r.id).unwrap_or_default())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        roles.push(role_grant(r)?);
    }
    Ok(Bundle {
        roles,
        revoked_session_jti: snapshot.revoked,
        jwks: keys.jwks.clone(),
    })
}

/// The host's grants for some of a tenant's roles, each role's codes checked on their own. A host
/// that answers for a role it was not asked about, or with a catalog or platform code, fails the
/// read closed: it cannot mint catalog or platform authority through its grants.
async fn host_grants(
    host: &IamHost,
    tx: &mut InTx<'_>,
    tenant: &str,
    roles: &[String],
) -> Result<BTreeMap<String, BTreeSet<String>>> {
    if roles.is_empty() {
        return Ok(BTreeMap::new());
    }
    let grants = host.grants.codes(tx, tenant, roles).await?;
    for (role, codes) in &grants {
        if !roles.contains(role) || host.catalog.check_extra_grants(codes).is_err() {
            return Err(Error::Unavailable);
        }
    }
    Ok(grants)
}

/// One compiled role: its codes within the receiver's per-role bound.
fn role_grant(r: Grant) -> Result<crate::infrastructure::postgres_write::role_bundle::RoleGrant> {
    if r.permissions.len() > MAX_PERMISSIONS_PER_ROLE {
        return Err(Error::bad(format!(
            "role {} holds more than {MAX_PERMISSIONS_PER_ROLE} permission codes",
            r.id
        )));
    }
    Ok(
        crate::infrastructure::postgres_write::role_bundle::RoleGrant {
            role_id: r.id,
            scope_type: r.scope_type,
            scope_id: r.scope_id,
            code: r.code,
            permissions: r.permissions,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant(codes: usize) -> Grant {
        Grant {
            id: "r-1".into(),
            scope_type: "tenant".into(),
            scope_id: "1001".into(),
            code: "tenant_owner".into(),
            permissions: (0..codes).map(|i| format!("admin:c{i:04}")).collect(),
        }
    }

    /// A role over the receiver's per-role bound is refused instead of cutting codes off.
    #[test]
    fn a_role_over_the_bound_is_refused_not_truncated() {
        let full = role_grant(grant(MAX_PERMISSIONS_PER_ROLE)).unwrap();
        assert_eq!(full.permissions.len(), MAX_PERMISSIONS_PER_ROLE);
        assert!(role_grant(grant(MAX_PERMISSIONS_PER_ROLE + 1)).is_err());
    }
}
