use std::collections::HashMap;

use crate::IamCoreError;
use crate::domain::cache::PermissionCache;
use crate::domain::dto::ApiResourceDto;
use sqlx::{PgPool, Row, postgres::PgRow};

use super::SqlxIamRepository;

pub(crate) const USER_PERMS_CACHE_TTL_SECS: usize = 300;

/// 与 `resolve_user_permissions` 写入的 Redis key 一致；变更 `flare_iam_user_roles` 后应对该 key 执行 `DEL`。
pub fn user_perm_cache_key(tenant_id: &str, user_sub: &str) -> String {
    format!("rbac:v1:tenant:{tenant_id}:user:{user_sub}:perms")
}

pub(crate) async fn invalidate_user_perm_cache<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    user_sub: &str,
) {
    let cache_key = user_perm_cache_key(tenant_id, user_sub);
    let _ = repo.cache().cache_del(&cache_key).await;
}

pub(crate) async fn invalidate_role_users_perm_cache<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    role_id: &str,
) -> Result<(), IamCoreError> {
    let rows = sqlx::query(
        r#"
            SELECT tenant_id::text AS tenant_id, user_sub
            FROM flare_iam_user_roles
            WHERE role_id = $1
            "#,
    )
    .bind(role_id)
    .fetch_all(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("load role users failed: {e}")))?;

    for row in rows {
        let tenant_id: String = row.get("tenant_id");
        let user_sub: String = row.get("user_sub");
        invalidate_user_perm_cache(repo, &tenant_id, &user_sub).await;
    }
    Ok(())
}

pub(crate) async fn invalidate_permission_users_cache_by_code<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    code: &str,
) -> Result<(), IamCoreError> {
    let rows = sqlx::query(
        r#"
            SELECT DISTINCT ur.tenant_id::text AS tenant_id, ur.user_sub
            FROM flare_iam_user_roles ur
            JOIN flare_iam_role_permissions rp ON rp.role_id = ur.role_id
            JOIN flare_iam_permissions p ON p.id = rp.permission_id
            WHERE p.code = $1
            UNION
            SELECT DISTINCT su.tenant_id::text AS tenant_id, su.user_sub
            FROM flare_iam_tenant_superusers su
            JOIN flare_iam_tenant_permissions tp ON tp.tenant_id = su.tenant_id
            JOIN flare_iam_permissions p ON p.id = tp.permission_id
            WHERE p.code = $1
            "#,
    )
    .bind(code)
    .fetch_all(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("load permission users failed: {e}")))?;

    for row in rows {
        let tenant_id: String = row.get("tenant_id");
        let user_sub: String = row.get("user_sub");
        invalidate_user_perm_cache(repo, &tenant_id, &user_sub).await;
    }
    Ok(())
}

/// 某 `user_sub` 在所有租户下的权限缓存一并删除（目录用户改密、停用等）。
pub(crate) async fn invalidate_user_perm_cache_all_tenants<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    user_sub: &str,
) -> Result<(), IamCoreError> {
    let rows = sqlx::query(
        r#"
            SELECT DISTINCT tenant_id::text AS tenant_id
            FROM flare_iam_user_roles
            WHERE user_sub = $1
            UNION
            SELECT DISTINCT tenant_id::text AS tenant_id
            FROM flare_iam_tenant_superusers
            WHERE user_sub = $1
            "#,
    )
    .bind(user_sub)
    .fetch_all(repo.pool())
    .await
    .map_err(|e| {
        IamCoreError::ExternalService(format!("load user tenants for cache purge failed: {e}"))
    })?;
    for row in rows {
        let tenant_id: String = row.get("tenant_id");
        invalidate_user_perm_cache(repo, &tenant_id, user_sub).await;
    }
    Ok(())
}

pub(crate) async fn invalidate_tenant_users_perm_cache<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
) -> Result<(), IamCoreError> {
    let rows = sqlx::query(
        r#"
            SELECT DISTINCT user_sub
            FROM flare_iam_user_roles
            WHERE tenant_id = $1
            UNION
            SELECT DISTINCT user_sub
            FROM flare_iam_tenant_superusers
            WHERE tenant_id = $1
            "#,
    )
    .bind(tenant_id)
    .fetch_all(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("load tenant users failed: {e}")))?;
    for row in rows {
        let user_sub: String = row.get("user_sub");
        invalidate_user_perm_cache(repo, tenant_id, &user_sub).await;
    }
    Ok(())
}

pub(crate) fn permission_code_to_obj_act(code: &str) -> Option<(String, String)> {
    let raw = code.trim();
    let idx = raw.rfind(':')?;
    let (obj, act_with_colon) = raw.split_at(idx);
    let act = act_with_colon.strip_prefix(':')?;
    if obj.is_empty() || act.is_empty() {
        return None;
    }
    Some((obj.to_string(), act.to_string()))
}

pub(crate) async fn load_permission_resources_map(
    pool: &PgPool,
) -> Result<HashMap<String, Vec<ApiResourceDto>>, IamCoreError> {
    let route_rows = sqlx::query(
        r#"
            SELECT h.method,
                   h.path_pattern,
                   h.priority,
                   COALESCE(
                       NULLIF(TRIM(p.code), ''),
                       CASE
                           WHEN NULLIF(TRIM(h.obj), '') IS NOT NULL
                                AND NULLIF(TRIM(h.act), '') IS NOT NULL
                           THEN TRIM(h.obj) || ':' || TRIM(h.act)
                       END
                   ) AS perm_key
            FROM flare_iam_http_route_policies h
            LEFT JOIN flare_iam_permissions p ON p.id = h.permission_id
            WHERE h.bypass = FALSE
            ORDER BY h.priority DESC, length(h.path_pattern) DESC, h.method ASC, h.path_pattern ASC
            "#,
    )
    .fetch_all(pool)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("list permission resources failed: {e}")))?;
    let mut resources_map: HashMap<String, Vec<ApiResourceDto>> = HashMap::new();
    for r in route_rows {
        let perm_key: Option<String> = r.get("perm_key");
        let Some(key) = perm_key.filter(|s| !s.is_empty()) else {
            continue;
        };
        resources_map.entry(key).or_default().push(ApiResourceDto {
            method: r.get("method"),
            path_pattern: r.get("path_pattern"),
            priority: r.get("priority"),
        });
    }
    Ok(resources_map)
}

pub(crate) fn permission_dto_from_row(
    row: &PgRow,
    resources_map: &HashMap<String, Vec<ApiResourceDto>>,
) -> crate::domain::dto::PermissionDto {
    use crate::domain::dto::PermissionDto;
    let code: String = row.get("code");
    PermissionDto {
        code: code.clone(),
        name: row.get("name"),
        description: row.try_get("description").ok(),
        resource_type: row.get("resource_type"),
        parent_code: row.try_get("parent_code").ok(),
        route_name: row.try_get("route_name").ok(),
        route_path: row.try_get("route_path").ok(),
        component_path: row.try_get("component_path").ok(),
        icon: row.try_get("icon").ok(),
        sort_order: row.get("sort_order"),
        visible: row.get("visible"),
        api_method: row.try_get("api_method").ok(),
        api_path: row.try_get("api_path").ok(),
        api_resources: resources_map.get(&code).cloned().unwrap_or_default(),
    }
}
