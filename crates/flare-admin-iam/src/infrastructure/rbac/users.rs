use crate::IamCoreError;
use crate::domain::cache::PermissionCache;
use crate::domain::dto::{PermissionDto, RoleDto};
use sqlx::Row;

use super::SqlxIamRepository;
use super::helpers;

pub(crate) async fn assign_user_role<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    user_sub: &str,
    role_id: &str,
) -> Result<(), IamCoreError> {
    let affected = sqlx::query(
        r#"
            INSERT INTO flare_iam_user_roles (tenant_id, user_sub, role_id)
            SELECT $1, $2, r.id
            FROM flare_iam_roles r
            WHERE r.id = $3 AND r.tenant_id = $1
            ON CONFLICT (tenant_id, user_sub, role_id) DO NOTHING
            "#,
    )
    .bind(tenant_id)
    .bind(user_sub.trim())
    .bind(role_id)
    .execute(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("assign user role failed: {e}")))?
    .rows_affected();
    if affected == 0 {
        let exists: Option<String> = sqlx::query_scalar(
            "SELECT id::text FROM flare_iam_roles WHERE id = $1 AND tenant_id = $2",
        )
        .bind(role_id)
        .bind(tenant_id)
        .fetch_optional(repo.pool())
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("check role scope failed: {e}")))?;
        if exists.is_none() {
            return Err(IamCoreError::Validation(
                "role does not belong to tenant".into(),
            ));
        }
    }

    helpers::invalidate_user_perm_cache(repo, tenant_id, user_sub.trim()).await;
    Ok(())
}

pub(crate) async fn remove_user_role<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    user_sub: &str,
    role_id: &str,
) -> Result<(), IamCoreError> {
    sqlx::query(
        r#"
            DELETE FROM flare_iam_user_roles
            WHERE tenant_id = $1 AND user_sub = $2 AND role_id = $3
            "#,
    )
    .bind(tenant_id)
    .bind(user_sub.trim())
    .bind(role_id)
    .execute(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("remove user role failed: {e}")))?;
    helpers::invalidate_user_perm_cache(repo, tenant_id, user_sub.trim()).await;
    Ok(())
}

pub(crate) async fn list_user_roles<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    user_sub: &str,
) -> Result<Vec<RoleDto>, IamCoreError> {
    let rows = sqlx::query(
        r#"
            SELECT r.id::text AS id, r.tenant_id::text AS tenant_id, r.code, r.name, r.description
            FROM flare_iam_user_roles ur
            JOIN flare_iam_roles r ON r.id = ur.role_id
            WHERE ur.tenant_id = $1 AND ur.user_sub = $2
            ORDER BY r.code ASC
            "#,
    )
    .bind(tenant_id)
    .bind(user_sub.trim())
    .fetch_all(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("list user roles failed: {e}")))?;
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

pub(crate) async fn resolve_user_permissions<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    user_sub: &str,
) -> Result<Vec<String>, IamCoreError> {
    let cache_key = helpers::user_perm_cache_key(tenant_id, user_sub);
    if let Ok(Some(raw)) = repo.cache().cache_get(&cache_key).await
        && let Ok(cached) = serde_json::from_str::<Vec<String>>(&raw)
    {
        return Ok(cached);
    }

    // 递归并入 parent_code 祖先（基集来自角色∩租户池或租户超级用户∩租户池；祖先可不在池内）。否则仅勾选子菜单时导航树无法挂载。
    // `flare_iam_tenant_superusers`：免角色绑定，基集为租户权限池内权限（平台级 RBAC 子树不在池内，见 tenant_permission_pool_forbidden_code）。
    let rows = sqlx::query(
        r#"
            WITH RECURSIVE eff AS (
                SELECT DISTINCT p.code, p.parent_code
                FROM flare_iam_user_roles ur
                JOIN flare_iam_role_permissions rp ON rp.role_id = ur.role_id
                JOIN flare_iam_tenant_permissions tp
                  ON tp.tenant_id = ur.tenant_id
                 AND tp.permission_id = rp.permission_id
                JOIN flare_iam_permissions p ON p.id = rp.permission_id
                WHERE ur.tenant_id = $1 AND ur.user_sub = $2
                UNION
                SELECT DISTINCT p.code, p.parent_code
                FROM flare_iam_tenant_superusers su
                JOIN flare_iam_tenant_permissions tp
                  ON tp.tenant_id = su.tenant_id
                 AND tp.tenant_id = $1
                JOIN flare_iam_permissions p ON p.id = tp.permission_id
                WHERE su.tenant_id = $1 AND su.user_sub = $2
                -- 沿 parent_code 向上补全祖先：不要求祖先在租户池内（否则只选子权限时缺父分组 `admin:rbac` 等，菜单树不显示）
                UNION
                SELECT p.code, p.parent_code
                FROM flare_iam_permissions p
                JOIN eff e ON p.code = e.parent_code
                WHERE e.parent_code IS NOT NULL AND btrim(e.parent_code) <> ''
            )
            SELECT DISTINCT code
            FROM eff
            ORDER BY code ASC
            "#,
    )
    .bind(tenant_id)
    .bind(user_sub)
    .fetch_all(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("resolve user permissions failed: {e}")))?;

    let perms: Vec<String> = rows.into_iter().map(|r| r.get("code")).collect();
    if let Ok(raw) = serde_json::to_string(&perms) {
        let _ = repo
            .cache()
            .cache_set_ex(&cache_key, &raw, helpers::USER_PERMS_CACHE_TTL_SECS)
            .await;
    }
    Ok(perms)
}

pub(crate) async fn resolve_user_permission_resources<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    user_sub: &str,
) -> Result<Vec<PermissionDto>, IamCoreError> {
    let rows = sqlx::query(
        r#"
            WITH RECURSIVE eff AS (
                SELECT DISTINCT p.code, p.name, p.description, p.resource_type, p.parent_code, p.route_name, p.route_path,
                       p.component_path, p.icon, p.sort_order, p.visible, p.api_method, p.api_path
                FROM flare_iam_user_roles ur
                JOIN flare_iam_role_permissions rp ON rp.role_id = ur.role_id
                JOIN flare_iam_tenant_permissions tp
                  ON tp.tenant_id = ur.tenant_id
                 AND tp.permission_id = rp.permission_id
                JOIN flare_iam_permissions p ON p.id = rp.permission_id
                WHERE ur.tenant_id = $1 AND ur.user_sub = $2
                UNION
                SELECT DISTINCT p.code, p.name, p.description, p.resource_type, p.parent_code, p.route_name, p.route_path,
                       p.component_path, p.icon, p.sort_order, p.visible, p.api_method, p.api_path
                FROM flare_iam_tenant_superusers su
                JOIN flare_iam_tenant_permissions tp
                  ON tp.tenant_id = su.tenant_id
                 AND tp.tenant_id = $1
                JOIN flare_iam_permissions p ON p.id = tp.permission_id
                WHERE su.tenant_id = $1 AND su.user_sub = $2
                UNION
                -- 同上：祖先来自 flare_iam_permissions，不必在租户池
                SELECT p.code, p.name, p.description, p.resource_type, p.parent_code, p.route_name, p.route_path,
                       p.component_path, p.icon, p.sort_order, p.visible, p.api_method, p.api_path
                FROM flare_iam_permissions p
                JOIN eff e ON p.code = e.parent_code
                WHERE e.parent_code IS NOT NULL AND btrim(e.parent_code) <> ''
            )
            SELECT DISTINCT ON (code) code, name, description, resource_type, parent_code, route_name, route_path,
                   component_path, icon, sort_order, visible, api_method, api_path
            FROM eff
            ORDER BY code, sort_order ASC, name ASC
            "#,
    )
    .bind(tenant_id)
    .bind(user_sub)
    .fetch_all(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("resolve user permission resources failed: {e}")))?;
    Ok(rows
        .into_iter()
        .map(|r| PermissionDto {
            code: r.get("code"),
            name: r.get("name"),
            description: r.try_get("description").ok(),
            resource_type: r.get("resource_type"),
            parent_code: r.try_get("parent_code").ok(),
            route_name: r.try_get("route_name").ok(),
            route_path: r.try_get("route_path").ok(),
            component_path: r.try_get("component_path").ok(),
            icon: r.try_get("icon").ok(),
            sort_order: r.get("sort_order"),
            visible: r.get("visible"),
            api_method: r.try_get("api_method").ok(),
            api_path: r.try_get("api_path").ok(),
            api_resources: Vec::new(),
        })
        .collect())
}

pub(crate) async fn user_has_permission<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    user_sub: &str,
    permission_code: &str,
) -> Result<bool, IamCoreError> {
    let all = resolve_user_permissions(repo, tenant_id, user_sub).await?;
    Ok(all.iter().any(|x| x == permission_code))
}
