use iam_core::IamCoreError;
use iam_rbac_core::PermissionCache;
use iam_rbac_core::domain::repository::EmployeeLoginCredential;
use iam_rbac_core::dto::{EmployeeDto, EmployeeListFilter};
use sqlx::Row;
use sqlx::types::chrono::{DateTime, Utc};

use super::SqlxIamRepository;
use super::helpers;

fn opt_trim(s: Option<&str>) -> Option<String> {
    s.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn map_employee_dto(row: &sqlx::postgres::PgRow) -> EmployeeDto {
    let tenant_id: Option<String> = row.try_get("tenant_id").ok().flatten();
    let avatar: Option<String> = row.try_get("avatar").ok().flatten();
    let phone: Option<String> = row.try_get("phone").ok().flatten();
    let email: Option<String> = row.try_get("email").ok().flatten();
    let has_password: bool = row.try_get("has_password").unwrap_or(true);
    let created_ms: i64 = row.get("created_at");
    let updated_ms: i64 = row.get("updated_at");
    EmployeeDto {
        id: row.get("id"),
        username: row.get("username"),
        display_name: row.get("display_name"),
        tenant_id: tenant_id.filter(|s| !s.is_empty()),
        avatar: avatar.filter(|s| !s.is_empty()),
        phone: phone.filter(|s| !s.is_empty()),
        email: email.filter(|s| !s.is_empty()),
        has_password,
        is_active: row.get("is_active"),
        attrs: row
            .try_get::<serde_json::Value, _>("attrs")
            .unwrap_or_else(|_| serde_json::json!({})),
        created_at: DateTime::<Utc>::from_timestamp_millis(created_ms)
            .unwrap_or(DateTime::<Utc>::UNIX_EPOCH),
        updated_at: DateTime::<Utc>::from_timestamp_millis(updated_ms)
            .unwrap_or(DateTime::<Utc>::UNIX_EPOCH),
    }
}

const EMPLOYEE_SELECT: &str = r#"SELECT id, tenant_id::text AS tenant_id, username, display_name, avatar, phone, email,
           (length(trim(coalesce(password_hash, ''))) > 0) AS has_password,
           attrs, is_active, created_at, updated_at
    FROM flare_iam_employees"#;

pub(crate) async fn resolve_login_tenant_id_for_employee<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_code: Option<&str>,
) -> Result<String, IamCoreError> {
    if let Some(code) = tenant_code.map(str::trim).filter(|s| !s.is_empty()) {
        let id: Option<String> = sqlx::query_scalar(
            r#"
            SELECT id::text FROM flare_iam_tenants
            WHERE lower(code) = lower($1) AND is_active = TRUE
            LIMIT 1
            "#,
        )
        .bind(code)
        .fetch_optional(repo.pool())
        .await
        .map_err(|e| {
            IamCoreError::ExternalService(format!("resolve tenant by code failed: {e}"))
        })?;
        return id
            .ok_or_else(|| IamCoreError::Validation("unknown or inactive tenant code".into()));
    }
    let id: Option<String> = sqlx::query_scalar(
        r#"
        SELECT id::text FROM flare_iam_tenants
        WHERE lower(code) = 'default' AND is_active = TRUE
        ORDER BY created_at ASC
        LIMIT 1
        "#,
    )
    .fetch_optional(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("resolve default tenant failed: {e}")))?;
    id.ok_or_else(|| {
        IamCoreError::ExternalService("default tenant (code=default) not found".into())
    })
}

fn ilike_pattern(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{s}%"))
}

pub(crate) async fn list_employees<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    limit: i64,
    offset: i64,
    filter: &EmployeeListFilter,
    tenant_id: Option<&str>,
) -> Result<Vec<EmployeeDto>, IamCoreError> {
    let limit = limit.clamp(1, 500);
    let offset = offset.max(0);
    let username_pat = ilike_pattern(filter.username.as_deref());
    let display_name_pat = ilike_pattern(filter.display_name.as_deref());
    let phone_pat = ilike_pattern(filter.phone.as_deref());
    let email_pat = ilike_pattern(filter.email.as_deref());
    let tid = tenant_id.map(str::trim).filter(|s| !s.is_empty());

    let rows = if let Some(tid) = tid {
        sqlx::query(
            r#"
            SELECT e.id, e.tenant_id::text AS tenant_id, e.username, e.display_name, e.avatar, e.phone, e.email,
                   (length(trim(coalesce(e.password_hash, ''))) > 0) AS has_password,
                   e.attrs, e.is_active, e.created_at, e.updated_at
            FROM flare_iam_employees e
            WHERE e.tenant_id = $1
              AND ($2::text IS NULL OR e.username ILIKE $2)
              AND ($3::text IS NULL OR e.display_name ILIKE $3)
              AND ($4::text IS NULL OR e.phone ILIKE $4)
              AND ($5::text IS NULL OR e.email ILIKE $5)
            ORDER BY e.created_at DESC
            LIMIT $6 OFFSET $7
            "#,
        )
        .bind(tid)
        .bind(username_pat)
        .bind(display_name_pat)
        .bind(phone_pat)
        .bind(email_pat)
        .bind(limit)
        .bind(offset)
        .fetch_all(repo.pool())
        .await
    } else {
        sqlx::query(
            r#"
            SELECT id, tenant_id::text AS tenant_id, username, display_name, avatar, phone, email,
                   (length(trim(coalesce(password_hash, ''))) > 0) AS has_password,
                   attrs, is_active, created_at, updated_at
            FROM flare_iam_employees
            WHERE ($1::text IS NULL OR username ILIKE $1)
              AND ($2::text IS NULL OR display_name ILIKE $2)
              AND ($3::text IS NULL OR phone ILIKE $3)
              AND ($4::text IS NULL OR email ILIKE $4)
            ORDER BY created_at DESC
            LIMIT $5 OFFSET $6
            "#,
        )
        .bind(username_pat)
        .bind(display_name_pat)
        .bind(phone_pat)
        .bind(email_pat)
        .bind(limit)
        .bind(offset)
        .fetch_all(repo.pool())
        .await
    }
    .map_err(|e| IamCoreError::ExternalService(format!("list employees failed: {e}")))?;
    Ok(rows.iter().map(map_employee_dto).collect())
}

pub(crate) async fn get_employee<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    id: &str,
    tenant_id: Option<&str>,
) -> Result<Option<EmployeeDto>, IamCoreError> {
    let row = if let Some(tid) = tenant_id.map(str::trim).filter(|s| !s.is_empty()) {
        sqlx::query(
            r#"
            SELECT e.id, e.tenant_id::text AS tenant_id, e.username, e.display_name, e.avatar, e.phone, e.email,
                   (length(trim(coalesce(e.password_hash, ''))) > 0) AS has_password,
                   e.attrs, e.is_active, e.created_at, e.updated_at
            FROM flare_iam_employees e
            WHERE e.id = $1 AND e.tenant_id = $2
            "#,
        )
        .bind(id.trim())
        .bind(tid)
        .fetch_optional(repo.pool())
        .await
    } else {
        let sql = format!(
            r#"
        {}
        WHERE id = $1
        "#,
            EMPLOYEE_SELECT
        );
        sqlx::query(&sql)
            .bind(id.trim())
            .fetch_optional(repo.pool())
            .await
    }
    .map_err(|e| IamCoreError::ExternalService(format!("get employee failed: {e}")))?;
    Ok(row.map(|r| map_employee_dto(&r)))
}

pub(crate) async fn find_employee_login_credential<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    username: &str,
    tenant_id: Option<&str>,
    global_super_admin_only: bool,
) -> Result<Option<EmployeeLoginCredential>, IamCoreError> {
    let uname = username.trim();
    let row = if global_super_admin_only {
        sqlx::query(
            r#"
            SELECT id, username, password_hash, is_active, tenant_id::text AS tenant_id
            FROM flare_iam_employees
            WHERE lower(trim(username)) = lower(trim($1)) AND tenant_id IS NULL
            "#,
        )
        .bind(uname)
        .fetch_optional(repo.pool())
        .await
    } else {
        let tid = tenant_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                IamCoreError::ExternalService("employee login tenant scope missing".into())
            })?;
        sqlx::query(
            r#"
            SELECT id, username, password_hash, is_active, tenant_id::text AS tenant_id
            FROM flare_iam_employees
            WHERE lower(trim(username)) = lower(trim($1)) AND tenant_id = $2
            "#,
        )
        .bind(uname)
        .bind(tid)
        .fetch_optional(repo.pool())
        .await
    }
    .map_err(|e| {
        IamCoreError::ExternalService(format!("employee credential lookup failed: {e}"))
    })?;
    Ok(row.map(|r| EmployeeLoginCredential {
        id: r.get("id"),
        username: r.get("username"),
        password_hash: r.get("password_hash"),
        is_active: r.get("is_active"),
        tenant_id: r.try_get("tenant_id").ok().flatten(),
    }))
}

pub(crate) async fn find_tenanted_employee_login_by_username<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    username: &str,
) -> Result<Option<EmployeeLoginCredential>, IamCoreError> {
    let uname = username.trim();
    let rows = sqlx::query(
        r#"
        SELECT id, username, password_hash, is_active, tenant_id::text AS tenant_id
        FROM flare_iam_employees
        WHERE lower(trim(username)) = lower(trim($1)) AND tenant_id IS NOT NULL
        "#,
    )
    .bind(uname)
    .fetch_all(repo.pool())
    .await
    .map_err(|e| {
        IamCoreError::ExternalService(format!(
            "employee credential lookup by username failed: {e}"
        ))
    })?;

    match rows.len() {
        0 => Ok(None),
        1 => Ok(Some(EmployeeLoginCredential {
            id: rows[0].get("id"),
            username: rows[0].get("username"),
            password_hash: rows[0].get("password_hash"),
            is_active: rows[0].get("is_active"),
            tenant_id: rows[0].try_get("tenant_id").ok().flatten(),
        })),
        _ => Err(IamCoreError::Validation(
            "同一用户名存在于多个租户，请指定 tenant_code".into(),
        )),
    }
}

pub(crate) async fn create_employee<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    id: &str,
    username: &str,
    password_hash: &str,
    display_name: &str,
    avatar: Option<&str>,
    phone: Option<&str>,
    email: Option<&str>,
    attrs: &serde_json::Value,
) -> Result<EmployeeDto, IamCoreError> {
    let row = sqlx::query(
        r#"
        INSERT INTO flare_iam_employees (tenant_id, id, username, password_hash, display_name, avatar, phone, email, attrs, is_active)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::jsonb, TRUE)
        RETURNING id, tenant_id::text AS tenant_id, username, display_name, avatar, phone, email,
                  (length(trim(coalesce(password_hash, ''))) > 0) AS has_password,
                  attrs, is_active, created_at, updated_at
        "#,
    )
    .bind(tenant_id.trim())
    .bind(id)
    .bind(username.trim())
    .bind(password_hash)
    .bind(display_name)
    .bind(opt_trim(avatar).as_deref())
    .bind(opt_trim(phone).as_deref())
    .bind(opt_trim(email).as_deref())
    .bind(attrs)
    .fetch_one(repo.pool())
    .await
    .map_err(|e| {
        if let Some(db) = e.as_database_error() {
            let ctn = db.constraint();
            if matches!(
                ctn,
                Some("iam_employees_uq_tenant_username") | Some("iam_employees_uq_global_username")
            ) {
                return IamCoreError::Validation("username already exists in this tenant".into());
            }
        }
        IamCoreError::ExternalService(format!("create employee failed: {e}"))
    })?;
    Ok(map_employee_dto(&row))
}

pub(crate) async fn update_employee<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    id: &str,
    display_name: Option<&str>,
    password_hash: Option<&str>,
    is_active: Option<bool>,
    avatar: Option<&str>,
    phone: Option<&str>,
    email: Option<&str>,
    attrs: Option<&serde_json::Value>,
) -> Result<Option<EmployeeDto>, IamCoreError> {
    let row = sqlx::query(
        r#"
        UPDATE flare_iam_employees
        SET
            display_name = COALESCE($2, display_name),
            password_hash = COALESCE($3, password_hash),
            is_active = COALESCE($4, is_active),
            attrs = COALESCE($5::jsonb, attrs),
            avatar = COALESCE($6, avatar),
            phone = COALESCE($7, phone),
            email = COALESCE($8, email),
            updated_at = ms_now()
        WHERE id = $1
        RETURNING id, tenant_id::text AS tenant_id, username, display_name, avatar, phone, email,
                  (length(trim(coalesce(password_hash, ''))) > 0) AS has_password,
                  attrs, is_active, created_at, updated_at
        "#,
    )
    .bind(id.trim())
    .bind(display_name)
    .bind(password_hash)
    .bind(is_active)
    .bind(attrs)
    .bind(opt_trim(avatar).as_deref())
    .bind(opt_trim(phone).as_deref())
    .bind(opt_trim(email).as_deref())
    .fetch_optional(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("update employee failed: {e}")))?;
    if row.is_some() {
        helpers::invalidate_user_perm_cache_all_tenants(repo, id.trim()).await?;
    }
    Ok(row.map(|r| map_employee_dto(&r)))
}

pub(crate) async fn delete_employee<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    id: &str,
    tenant_id: &str,
) -> Result<(), IamCoreError> {
    let id = id.trim();
    let tenant_id = tenant_id.trim();
    if id.is_empty() || tenant_id.is_empty() {
        return Err(IamCoreError::Validation("id and tenant_id required".into()));
    }

    let mut tx = repo
        .pool()
        .begin()
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("begin tx failed: {e}")))?;

    sqlx::query(
        r#"
        DELETE FROM flare_iam_user_roles
        WHERE tenant_id = $1 AND user_sub = $2
        "#,
    )
    .bind(tenant_id)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("delete user roles failed: {e}")))?;

    sqlx::query(
        r#"
        DELETE FROM flare_iam_tenant_superusers
        WHERE tenant_id = $1 AND user_sub = $2
        "#,
    )
    .bind(tenant_id)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        IamCoreError::ExternalService(format!("delete tenant superuser row failed: {e}"))
    })?;

    let deleted = sqlx::query(
        r#"
        DELETE FROM flare_iam_employees
        WHERE id = $1 AND tenant_id = $2
        RETURNING id
        "#,
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("delete employee failed: {e}")))?;

    if deleted.is_none() {
        tx.rollback()
            .await
            .map_err(|e| IamCoreError::ExternalService(format!("rollback failed: {e}")))?;
        return Err(IamCoreError::Validation("employee not found".into()));
    }

    tx.commit()
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("commit failed: {e}")))?;

    helpers::invalidate_user_perm_cache_all_tenants(repo, id).await?;
    Ok(())
}
