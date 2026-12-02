use std::collections::HashSet;

use crate::IamCoreError;
use crate::domain::cache::PermissionCache;
use crate::domain::dto::RoleDto;
use crate::domain::tenant_pool_policy::tenant_permission_pool_forbidden_code;
use sqlx::Row;

use super::SqlxIamRepository;
use super::helpers;

pub(crate) async fn create_role<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    code: &str,
    name: &str,
    description: Option<&str>,
) -> Result<RoleDto, IamCoreError> {
    let code = code.trim().to_lowercase();
    let name = name.trim().to_string();
    if tenant_id.trim().is_empty() || code.is_empty() || name.is_empty() {
        return Err(IamCoreError::Validation(
            "tenant_id/code/name required".into(),
        ));
    }
    let row = sqlx::query(
        r#"
            INSERT INTO flare_iam_roles (tenant_id, code, name, description)
            VALUES ($1, $2, $3, $4)
            RETURNING id::text AS id, tenant_id::text AS tenant_id, code, name, description
            "#,
    )
    .bind(tenant_id)
    .bind(code)
    .bind(name)
    .bind(description.map(str::trim).filter(|x| !x.is_empty()))
    .fetch_one(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("create role failed: {e}")))?;
    Ok(RoleDto {
        id: row.get("id"),
        tenant_id: row.get("tenant_id"),
        code: row.get("code"),
        name: row.get("name"),
        description: row.try_get("description").ok(),
    })
}

pub(crate) async fn get_role<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    role_id: &str,
) -> Result<Option<RoleDto>, IamCoreError> {
    let row = sqlx::query(
        r#"
            SELECT id::text AS id, tenant_id::text AS tenant_id, code, name, description
            FROM flare_iam_roles
            WHERE id = $1 AND tenant_id = $2
            "#,
    )
    .bind(role_id)
    .bind(tenant_id)
    .fetch_optional(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("get role failed: {e}")))?;

    Ok(row.map(|r| RoleDto {
        id: r.get("id"),
        tenant_id: r.get("tenant_id"),
        code: r.get("code"),
        name: r.get("name"),
        description: r.try_get("description").ok(),
    }))
}

pub(crate) async fn update_role<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    role_id: &str,
    code: &str,
    name: &str,
    description: Option<&str>,
) -> Result<RoleDto, IamCoreError> {
    let code = code.trim().to_lowercase();
    let name = name.trim().to_string();
    if code.is_empty() || name.is_empty() {
        return Err(IamCoreError::Validation("role code/name required".into()));
    }
    let row = sqlx::query(
        r#"
            UPDATE flare_iam_roles
            SET code = $3, name = $4, description = $5, updated_at = ms_now()
            WHERE id = $1 AND tenant_id = $2
            RETURNING id::text AS id, tenant_id::text AS tenant_id, code, name, description
            "#,
    )
    .bind(role_id)
    .bind(tenant_id)
    .bind(code)
    .bind(name)
    .bind(description.map(str::trim).filter(|x| !x.is_empty()))
    .fetch_optional(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("update role failed: {e}")))?;
    let row = row.ok_or_else(|| {
        IamCoreError::Validation("role not found in tenant or tenant mismatch".into())
    })?;

    Ok(RoleDto {
        id: row.get("id"),
        tenant_id: row.get("tenant_id"),
        code: row.get("code"),
        name: row.get("name"),
        description: row.try_get("description").ok(),
    })
}

pub(crate) async fn delete_role<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    role_id: &str,
) -> Result<(), IamCoreError> {
    let in_tenant: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM flare_iam_roles WHERE id = $1 AND tenant_id = $2)",
    )
    .bind(role_id)
    .bind(tenant_id)
    .fetch_one(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("check role tenant failed: {e}")))?;
    if !in_tenant {
        return Err(IamCoreError::Validation(
            "role not found in tenant or tenant mismatch".into(),
        ));
    }
    helpers::invalidate_role_users_perm_cache(repo, role_id).await?;
    sqlx::query("DELETE FROM flare_iam_roles WHERE id = $1 AND tenant_id = $2")
        .bind(role_id)
        .bind(tenant_id)
        .execute(repo.pool())
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("delete role failed: {e}")))?;
    Ok(())
}

pub(crate) async fn list_roles<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
) -> Result<Vec<RoleDto>, IamCoreError> {
    let rows = sqlx::query(
        r#"
            SELECT id::text AS id, tenant_id::text AS tenant_id, code, name, description
            FROM flare_iam_roles
            WHERE tenant_id = $1
            ORDER BY created_at DESC
            "#,
    )
    .bind(tenant_id)
    .fetch_all(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("list roles failed: {e}")))?;
    Ok(rows
        .into_iter()
        .map(|r| RoleDto {
            id: r.get("id"),
            tenant_id: r.get("tenant_id"),
            code: r.get("code"),
            name: r.get("name"),
            description: r.try_get("description").ok(),
        })
        .collect())
}

pub(crate) async fn grant_role_permissions<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    role_id: &str,
    permission_codes: &[String],
) -> Result<(), IamCoreError> {
    let mut tx = repo
        .pool()
        .begin()
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("begin tx failed: {e}")))?;
    let role_tenant: String =
        sqlx::query_scalar("SELECT tenant_id::text FROM flare_iam_roles WHERE id = $1")
            .bind(role_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| IamCoreError::ExternalService(format!("load role tenant failed: {e}")))?
            .ok_or_else(|| IamCoreError::Validation("role not found".into()))?;
    if role_tenant != tenant_id {
        return Err(IamCoreError::Validation(
            "role not found in tenant or tenant mismatch".into(),
        ));
    }

    let wanted: HashSet<String> = permission_codes
        .iter()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    for code in &wanted {
        if tenant_permission_pool_forbidden_code(code) {
            return Err(IamCoreError::Validation(
                "permission code is reserved for platform operators and cannot be assigned to tenant roles"
                    .into(),
            ));
        }
    }

    sqlx::query("DELETE FROM flare_iam_role_permissions WHERE role_id = $1")
        .bind(role_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            IamCoreError::ExternalService(format!("clear role permissions failed: {e}"))
        })?;

    for code in wanted.iter() {
        sqlx::query(
            r#"
                INSERT INTO flare_iam_role_permissions (role_id, permission_id)
                SELECT $1, p.id
                FROM flare_iam_permissions p
                JOIN flare_iam_tenant_permissions tp
                  ON tp.permission_id = p.id
                 AND tp.tenant_id = $3
                WHERE lower(p.code) = $2
                ON CONFLICT DO NOTHING
                "#,
        )
        .bind(role_id)
        .bind(code)
        .bind(tenant_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("grant permission failed: {e}")))?;
    }

    let granted: HashSet<String> = sqlx::query_scalar(
        r#"
            SELECT lower(p.code)
            FROM flare_iam_role_permissions rp
            JOIN flare_iam_permissions p ON p.id = rp.permission_id
            WHERE rp.role_id = $1
            "#,
    )
    .bind(role_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("list granted role perms failed: {e}")))?
    .into_iter()
    .collect();

    if wanted != granted {
        return Err(IamCoreError::Validation(
            "one or more permission codes are not assigned to this tenant".into(),
        ));
    }

    tx.commit()
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("commit tx failed: {e}")))?;
    helpers::invalidate_role_users_perm_cache(repo, role_id).await?;
    Ok(())
}

pub(crate) async fn list_role_permission_codes<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    role_id: &str,
) -> Result<Vec<String>, IamCoreError> {
    let in_tenant: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM flare_iam_roles WHERE id = $1 AND tenant_id = $2)",
    )
    .bind(role_id)
    .bind(tenant_id)
    .fetch_one(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("check role tenant failed: {e}")))?;
    if !in_tenant {
        return Err(IamCoreError::Validation(
            "role not found in tenant or tenant mismatch".into(),
        ));
    }

    let rows = sqlx::query(
        r#"
            SELECT p.code
            FROM flare_iam_role_permissions rp
            JOIN flare_iam_roles r ON r.id = rp.role_id AND r.tenant_id = $2
            JOIN flare_iam_tenant_permissions tp ON tp.tenant_id = r.tenant_id AND tp.permission_id = rp.permission_id
            JOIN flare_iam_permissions p ON p.id = rp.permission_id
            WHERE rp.role_id = $1
            ORDER BY p.code ASC
            "#,
    )
    .bind(role_id)
    .bind(tenant_id)
    .fetch_all(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("list role permissions failed: {e}")))?;

    Ok(rows.into_iter().map(|r| r.get("code")).collect())
}
