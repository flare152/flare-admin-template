use std::collections::HashSet;

use crate::IamCoreError;
use crate::domain::cache::PermissionCache;
use crate::domain::dto::{
    PreparedTenantInitialAdmin, TenantAdminMeta, TenantAdminUserDto, TenantDto,
    TenantProvisionInput, TenantUpdatePayload,
};
use crate::domain::tenant_pool_policy::tenant_permission_pool_forbidden_code;
use sqlx::Row;

use super::SqlxIamRepository;
use super::helpers;

fn parse_tenant_admin(v: &serde_json::Value) -> TenantAdminMeta {
    let note = v
        .get("tenant_admin")
        .and_then(|x| x.get("note"))
        .and_then(|x| {
            x.as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });
    TenantAdminMeta { note }
}

fn tenant_blob_to_dto(
    id: String,
    code: String,
    name: String,
    is_active: bool,
    settings: serde_json::Value,
    tenant_admin_users: Vec<TenantAdminUserDto>,
) -> TenantDto {
    let tenant_admin = parse_tenant_admin(&settings);
    let mut settings_extra = settings;
    if let Some(obj) = settings_extra.as_object_mut() {
        obj.remove("tenant_admin");
    }
    TenantDto {
        id,
        code,
        name,
        is_active,
        tenant_admin,
        tenant_admin_users,
        settings_extra,
    }
}

fn parse_tenant_admin_users(value: serde_json::Value) -> Vec<TenantAdminUserDto> {
    serde_json::from_value(value).unwrap_or_default()
}

const TENANT_ADMIN_USERS_SQL: &str = r#"
COALESCE((
    SELECT jsonb_agg(
        jsonb_build_object(
            'user_sub', x.user_sub,
            'username', x.username,
            'display_name', x.display_name,
            'role_code', x.role_code,
            'role_name', x.role_name,
            'source', x.source,
            'is_active', x.is_active
        )
        ORDER BY x.source, x.role_code NULLS FIRST, x.username NULLS LAST, x.user_sub
    )
    FROM (
        SELECT DISTINCT ur.user_sub,
               e.username,
               e.display_name,
               e.is_active,
               r.code AS role_code,
               r.name AS role_name,
               'role' AS source
        FROM flare_iam_user_roles ur
        JOIN flare_iam_roles r ON r.id = ur.role_id
        LEFT JOIN flare_iam_employees e ON e.id = ur.user_sub
        WHERE ur.tenant_id = t.id
          AND lower(r.code) IN ('admin', 'super_admin')
        UNION
        SELECT DISTINCT su.user_sub,
               e.username,
               e.display_name,
               e.is_active,
               NULL::text AS role_code,
               NULL::text AS role_name,
               'tenant_superuser' AS source
        FROM flare_iam_tenant_superusers su
        LEFT JOIN flare_iam_employees e ON e.id = su.user_sub
        WHERE su.tenant_id = t.id
    ) x
), '[]'::jsonb)
"#;

fn tenant_parts_to_settings_blob(
    ta: &TenantAdminMeta,
    extra: &serde_json::Value,
) -> Result<serde_json::Value, IamCoreError> {
    if !extra.is_object() {
        return Err(IamCoreError::Validation(
            "settings_extra must be a JSON object".into(),
        ));
    }
    let mut map = serde_json::Map::new();
    map.insert(
        "tenant_admin".into(),
        serde_json::json!({ "note": ta.note }),
    );
    for (key, val) in extra.as_object().unwrap() {
        if key != "tenant_admin" {
            map.insert(key.clone(), val.clone());
        }
    }
    Ok(serde_json::Value::Object(map))
}

async fn insert_initial_admin(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: &str,
    admin: &PreparedTenantInitialAdmin,
) -> Result<(), IamCoreError> {
    let role_id: Option<String> = sqlx::query_scalar(
        "SELECT id::text FROM flare_iam_roles WHERE tenant_id = $1 AND lower(code) = lower($2)",
    )
    .bind(tenant_id)
    .bind(admin.role_code.trim())
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("resolve tenant role failed: {e}")))?;
    let role_id = role_id.ok_or_else(|| {
        IamCoreError::Validation(format!(
            "role '{}' not found for new tenant",
            admin.role_code.trim()
        ))
    })?;
    sqlx::query(
        r#"
        INSERT INTO flare_iam_employees (id, tenant_id, username, password_hash, display_name, avatar, phone, email, attrs, is_active)
        VALUES ($1, $2, $3, $4, $5, NULL, $6, $7, $8::jsonb, TRUE)
        "#,
    )
    .bind(&admin.id)
    .bind(tenant_id)
    .bind(admin.username.trim())
    .bind(&admin.password_hash)
    .bind(&admin.display_name)
    .bind(admin.phone.as_deref())
    .bind(admin.email.as_deref())
    .bind(&admin.attrs)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        if let Some(db) = e.as_database_error()
            && matches!(
                db.constraint(),
                Some("iam_employees_uq_tenant_username") | Some("iam_employees_uq_global_username")
            ) {
                return IamCoreError::Validation("initial_admin username already exists in this tenant".into());
            }
        IamCoreError::ExternalService(format!("create initial admin employee failed: {e}"))
    })?;
    sqlx::query(
        "INSERT INTO flare_iam_user_roles (tenant_id, user_sub, role_id) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind(tenant_id)
    .bind(&admin.id)
    .bind(&role_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("assign initial admin role failed: {e}")))?;
    Ok(())
}

pub(crate) async fn count_tenants<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
) -> Result<i64, IamCoreError> {
    let c: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM flare_iam_tenants")
        .fetch_one(repo.pool())
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("count tenants failed: {e}")))?;
    Ok(c)
}

pub(crate) async fn create_tenant<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    owner_sub: &str,
    input: TenantProvisionInput,
) -> Result<TenantDto, IamCoreError> {
    let code = input.code.trim().to_lowercase();
    let name = input.name.trim().to_string();
    if code.is_empty() || name.is_empty() {
        return Err(IamCoreError::Validation("tenant code/name required".into()));
    }
    let settings_json = tenant_parts_to_settings_blob(&input.tenant_admin, &input.settings_extra)?;
    let initial_admin = input.initial_admin;
    let mut tx = repo
        .pool()
        .begin()
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("begin tx failed: {e}")))?;
    let row = sqlx::query(
        r#"
            INSERT INTO flare_iam_tenants (code, name, settings)
            VALUES ($1, $2, $3::jsonb)
            RETURNING id::text AS id, code, name, is_active,
                      COALESCE(settings, '{}'::jsonb) AS settings,
                      '[]'::jsonb AS tenant_admin_users
            "#,
    )
    .bind(&code)
    .bind(&name)
    .bind(settings_json.clone())
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("create tenant failed: {e}")))?;

    let tenant_id: String = row.get("id");
    let super_admin_role_id: String = sqlx::query_scalar(
        "INSERT INTO flare_iam_roles (tenant_id, code, name, description) VALUES ($1,'super_admin','超级管理员','拥有租户全部权限') RETURNING id::text",
    )
    .bind(&tenant_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("create super admin role failed: {e}")))?;
    let admin_role_id: String = sqlx::query_scalar(
        "INSERT INTO flare_iam_roles (tenant_id, code, name, description) VALUES ($1,'admin','管理员','管理员') RETURNING id::text",
    )
    .bind(&tenant_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("create admin role failed: {e}")))?;
    sqlx::query(
        r#"
            INSERT INTO flare_iam_tenant_permissions (tenant_id, permission_id)
            SELECT $1, p.id
            FROM flare_iam_permissions p
            WHERE NOT (
                  lower(p.code) = 'admin:rbac:tenants' OR lower(p.code) LIKE 'admin:rbac:tenants:%'
               OR lower(p.code) = 'admin:rbac:permissions' OR lower(p.code) LIKE 'admin:rbac:permissions:%'
               OR lower(p.code) = 'admin:rbac:assignments' OR lower(p.code) LIKE 'admin:rbac:assignments:%'
            )
            ON CONFLICT DO NOTHING
            "#,
    )
    .bind(&tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        IamCoreError::ExternalService(format!("seed tenant permission pool failed: {e}"))
    })?;

    sqlx::query(
        r#"
            INSERT INTO flare_iam_role_permissions (role_id, permission_id)
            SELECT $1, tp.permission_id
            FROM flare_iam_tenant_permissions tp
            WHERE tp.tenant_id = $2
            ON CONFLICT DO NOTHING
            "#,
    )
    .bind(&super_admin_role_id)
    .bind(&tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("seed super admin perms failed: {e}")))?;

    sqlx::query("INSERT INTO flare_iam_role_permissions(role_id,permission_id) SELECT $1,permission_id FROM flare_iam_tenant_permissions WHERE tenant_id=$2 ON CONFLICT DO NOTHING")
        .bind(&admin_role_id).bind(&tenant_id).execute(&mut *tx).await
        .map_err(|e| IamCoreError::ExternalService(e.to_string()))?;

    if let Some(ref admin) = initial_admin {
        insert_initial_admin(&mut tx, &tenant_id, admin).await?;
    }

    tx.commit()
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("commit tx failed: {e}")))?;

    if let Some(admin) = initial_admin {
        helpers::invalidate_user_perm_cache_all_tenants(repo, admin.id.as_str()).await?;
    }
    helpers::invalidate_user_perm_cache(repo, &tenant_id, owner_sub.trim()).await;

    get_tenant(repo, &tenant_id)
        .await?
        .ok_or_else(|| IamCoreError::ExternalService("created tenant not found".into()))
}

pub(crate) async fn list_tenants_by_user_sub<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    user_sub: &str,
) -> Result<Vec<TenantDto>, IamCoreError> {
    let sql = format!(
        r#"
            SELECT t.id::text AS id, t.code, t.name, t.is_active,
                   COALESCE(t.settings, '{{}}'::jsonb) AS settings,
                   {TENANT_ADMIN_USERS_SQL} AS tenant_admin_users
            FROM flare_iam_tenants t
            WHERE EXISTS (
                SELECT 1
                FROM flare_iam_user_roles ur
                WHERE ur.tenant_id = t.id AND ur.user_sub = $1
            )
            OR EXISTS (
                SELECT 1
                FROM flare_iam_tenant_superusers su
                WHERE su.tenant_id = t.id AND su.user_sub = $1
            )
            OR EXISTS (
                SELECT 1
                FROM flare_iam_employees e
                WHERE e.id = $1 AND e.tenant_id IS NOT DISTINCT FROM t.id
            )
            ORDER BY t.created_at DESC
            "#
    );
    let rows = sqlx::query(&sql)
        .bind(user_sub)
        .fetch_all(repo.pool())
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("list user tenants failed: {e}")))?;

    Ok(rows
        .into_iter()
        .map(|r| {
            let settings: serde_json::Value = r.get("settings");
            let admin_users: serde_json::Value = r.get("tenant_admin_users");
            tenant_blob_to_dto(
                r.get("id"),
                r.get("code"),
                r.get("name"),
                r.get("is_active"),
                settings,
                parse_tenant_admin_users(admin_users),
            )
        })
        .collect())
}

pub(crate) async fn list_all_tenants<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
) -> Result<Vec<TenantDto>, IamCoreError> {
    let sql = format!(
        r#"
            SELECT t.id::text AS id, t.code, t.name, t.is_active,
                   COALESCE(t.settings, '{{}}'::jsonb) AS settings,
                   {TENANT_ADMIN_USERS_SQL} AS tenant_admin_users
            FROM flare_iam_tenants t
            ORDER BY t.created_at DESC
            "#
    );
    let rows = sqlx::query(&sql)
        .fetch_all(repo.pool())
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("list all tenants failed: {e}")))?;

    Ok(rows
        .into_iter()
        .map(|r| {
            let settings: serde_json::Value = r.get("settings");
            let admin_users: serde_json::Value = r.get("tenant_admin_users");
            tenant_blob_to_dto(
                r.get("id"),
                r.get("code"),
                r.get("name"),
                r.get("is_active"),
                settings,
                parse_tenant_admin_users(admin_users),
            )
        })
        .collect())
}

pub(crate) async fn get_tenant<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
) -> Result<Option<TenantDto>, IamCoreError> {
    let sql = format!(
        r#"
            SELECT t.id::text AS id, t.code, t.name, t.is_active,
                   COALESCE(t.settings, '{{}}'::jsonb) AS settings,
                   {TENANT_ADMIN_USERS_SQL} AS tenant_admin_users
            FROM flare_iam_tenants t
            WHERE t.id = $1
            "#
    );
    let row = sqlx::query(&sql)
        .bind(tenant_id)
        .fetch_optional(repo.pool())
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("get tenant failed: {e}")))?;

    Ok(row.map(|r| {
        let settings: serde_json::Value = r.get("settings");
        let admin_users: serde_json::Value = r.get("tenant_admin_users");
        tenant_blob_to_dto(
            r.get("id"),
            r.get("code"),
            r.get("name"),
            r.get("is_active"),
            settings,
            parse_tenant_admin_users(admin_users),
        )
    }))
}

pub(crate) async fn update_tenant<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    payload: &TenantUpdatePayload,
) -> Result<TenantDto, IamCoreError> {
    let code = payload.code.trim().to_lowercase();
    let name = payload.name.trim().to_string();
    if code.is_empty() || name.is_empty() {
        return Err(IamCoreError::Validation("tenant code/name required".into()));
    }
    let settings_json =
        tenant_parts_to_settings_blob(&payload.tenant_admin, &payload.settings_extra)?;
    let row = sqlx::query(
        r#"
            UPDATE flare_iam_tenants
            SET code = $2, name = $3, is_active = $4,
                settings = $5::jsonb, updated_at = ms_now()
            WHERE id = $1
            RETURNING id::text AS id, code, name, is_active,
                      COALESCE(settings, '{}'::jsonb) AS settings,
                      '[]'::jsonb AS tenant_admin_users
            "#,
    )
    .bind(tenant_id)
    .bind(&code)
    .bind(&name)
    .bind(payload.is_active)
    .bind(settings_json)
    .fetch_one(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("update tenant failed: {e}")))?;

    let settings_val: serde_json::Value = row.get("settings");
    let admin_users: serde_json::Value = row.get("tenant_admin_users");
    Ok(tenant_blob_to_dto(
        row.get("id"),
        row.get("code"),
        row.get("name"),
        row.get("is_active"),
        settings_val,
        parse_tenant_admin_users(admin_users),
    ))
}

pub(crate) async fn delete_tenant<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
) -> Result<(), IamCoreError> {
    sqlx::query("DELETE FROM flare_iam_tenants WHERE id = $1")
        .bind(tenant_id)
        .execute(repo.pool())
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("delete tenant failed: {e}")))?;
    Ok(())
}

pub(crate) async fn grant_tenant_permissions<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    permission_codes: &[String],
) -> Result<(), IamCoreError> {
    let wanted: HashSet<String> = permission_codes
        .iter()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    for code in &wanted {
        if tenant_permission_pool_forbidden_code(code) {
            return Err(IamCoreError::Validation(format!(
                "permission code cannot be included in tenant pool: {code}"
            )));
        }
    }
    let mut tx = repo
        .pool()
        .begin()
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("begin tx failed: {e}")))?;
    sqlx::query("DELETE FROM flare_iam_tenant_permissions WHERE tenant_id = $1")
        .bind(tenant_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            IamCoreError::ExternalService(format!("clear tenant permissions failed: {e}"))
        })?;
    for code in wanted.iter() {
        sqlx::query(
            r#"
                INSERT INTO flare_iam_tenant_permissions (tenant_id, permission_id)
                SELECT $1, p.id
                FROM flare_iam_permissions p
                WHERE lower(p.code) = $2
                ON CONFLICT DO NOTHING
                "#,
        )
        .bind(tenant_id)
        .bind(code)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            IamCoreError::ExternalService(format!("grant tenant permission failed: {e}"))
        })?;
    }
    sqlx::query(
        r#"
            DELETE FROM flare_iam_role_permissions rp
            USING flare_iam_roles r
            WHERE rp.role_id = r.id
              AND r.tenant_id = $1
              AND NOT EXISTS (
                  SELECT 1
                  FROM flare_iam_tenant_permissions tp
                  WHERE tp.tenant_id = $1
                    AND tp.permission_id = rp.permission_id
              )
            "#,
    )
    .bind(tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("prune role permissions failed: {e}")))?;

    sqlx::query(
        r#"
            INSERT INTO flare_iam_role_permissions (role_id, permission_id)
            SELECT r.id, tp.permission_id
            FROM flare_iam_roles r
            JOIN flare_iam_tenant_permissions tp ON tp.tenant_id = r.tenant_id
            WHERE r.tenant_id = $1
              AND lower(r.code) = 'super_admin'
            ON CONFLICT DO NOTHING
            "#,
    )
    .bind(tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        IamCoreError::ExternalService(format!("sync super_admin role permissions failed: {e}"))
    })?;

    let granted: HashSet<String> = sqlx::query_scalar(
        r#"
            SELECT lower(p.code)
            FROM flare_iam_tenant_permissions tp
            JOIN flare_iam_permissions p ON p.id = tp.permission_id
            WHERE tp.tenant_id = $1
            "#,
    )
    .bind(tenant_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("list granted tenant perms failed: {e}")))?
    .into_iter()
    .collect();

    if wanted != granted {
        return Err(IamCoreError::Validation(
            "one or more permission codes do not exist".into(),
        ));
    }

    tx.commit()
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("commit tx failed: {e}")))?;
    helpers::invalidate_tenant_users_perm_cache(repo, tenant_id).await?;
    Ok(())
}

pub(crate) async fn list_tenant_permission_codes<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
) -> Result<Vec<String>, IamCoreError> {
    let rows = sqlx::query(
        r#"
            SELECT p.code
            FROM flare_iam_tenant_permissions tp
            JOIN flare_iam_permissions p ON p.id = tp.permission_id
            WHERE tp.tenant_id = $1
            ORDER BY p.code ASC
            "#,
    )
    .bind(tenant_id)
    .fetch_all(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("list tenant permissions failed: {e}")))?;
    Ok(rows.into_iter().map(|r| r.get("code")).collect())
}
