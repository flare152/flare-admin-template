use std::collections::HashSet;

use crate::IamCoreError;
use crate::domain::cache::PermissionCache;
use crate::domain::dto::{ApiResourceDto, PermissionCodeDto, PermissionDto, PermissionUpsertDto};
use sqlx::Row;

use super::SqlxIamRepository;
use super::helpers;

pub(crate) async fn list_all_permission_codes<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
) -> Result<Vec<PermissionCodeDto>, IamCoreError> {
    let rows = sqlx::query("SELECT code FROM flare_iam_permissions ORDER BY code ASC")
        .fetch_all(repo.pool())
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("list permissions failed: {e}")))?;
    Ok(rows
        .into_iter()
        .map(|r| PermissionCodeDto {
            code: r.get("code"),
        })
        .collect())
}

pub(crate) async fn list_permissions<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
) -> Result<Vec<PermissionDto>, IamCoreError> {
    let resources_map = helpers::load_permission_resources_map(repo.pool()).await?;

    let rows = sqlx::query(
        r#"
            SELECT code, name, description, resource_type, parent_code, route_name, route_path,
                   component_path, icon, sort_order, visible, api_method, api_path
            FROM flare_iam_permissions
            ORDER BY sort_order ASC, code ASC
            "#,
    )
    .fetch_all(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("list permission details failed: {e}")))?;
    Ok(rows
        .iter()
        .map(|r| helpers::permission_dto_from_row(r, &resources_map))
        .collect())
}

pub(crate) async fn list_permission_roots_page<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    page: usize,
    page_size: usize,
    name: Option<&str>,
    code: Option<&str>,
    resource_type: Option<&str>,
) -> Result<(Vec<PermissionDto>, i64), IamCoreError> {
    let page = page.max(1);
    let page_size = page_size.clamp(1, 100);
    let offset = ((page - 1) * page_size) as i64;
    let limit = page_size as i64;
    let name_pat = name
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| format!("%{}%", x.to_lowercase()));
    let code_pat = code
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| format!("%{}%", x.to_lowercase()));
    let rt = resource_type.map(str::trim).filter(|x| !x.is_empty());
    let resources_map = helpers::load_permission_resources_map(repo.pool()).await?;
    let (total, rows) = if rt.is_none() && name_pat.is_none() && code_pat.is_none() {
        let total: i64 = sqlx::query_scalar(
            r#"
                SELECT COUNT(*)::bigint
                FROM flare_iam_permissions
                WHERE parent_code IS NULL OR parent_code = ''
                "#,
        )
        .fetch_one(repo.pool())
        .await
        .map_err(|e| {
            IamCoreError::ExternalService(format!("count permission roots page failed: {e}"))
        })?;

        let rows = sqlx::query(
            r#"
                SELECT code, name, description, resource_type, parent_code, route_name, route_path,
                       component_path, icon, sort_order, visible, api_method, api_path
                FROM flare_iam_permissions
                WHERE parent_code IS NULL OR parent_code = ''
                ORDER BY sort_order ASC, code ASC
                OFFSET $1
                LIMIT $2
                "#,
        )
        .bind(offset)
        .bind(limit)
        .fetch_all(repo.pool())
        .await
        .map_err(|e| {
            IamCoreError::ExternalService(format!("list permission roots page failed: {e}"))
        })?;
        (total, rows)
    } else {
        let total: i64 = sqlx::query_scalar(
            r#"
                WITH RECURSIVE matched AS (
                    SELECT code, parent_code
                    FROM flare_iam_permissions
                    WHERE ($1::text IS NULL OR resource_type = $1)
                      AND ($2::text IS NULL OR lower(name) LIKE $2)
                      AND ($3::text IS NULL OR lower(code) LIKE $3)
                ),
                ancestors AS (
                    SELECT code, parent_code
                    FROM matched
                    UNION ALL
                    SELECT p.code, p.parent_code
                    FROM flare_iam_permissions p
                    JOIN ancestors a ON a.parent_code = p.code
                ),
                root_codes AS (
                    SELECT DISTINCT code AS root_code
                    FROM ancestors
                    WHERE parent_code IS NULL OR parent_code = ''
                )
                SELECT COUNT(*)::bigint
                FROM flare_iam_permissions p
                WHERE (p.parent_code IS NULL OR p.parent_code = '')
                  AND p.code IN (SELECT root_code FROM root_codes)
                "#,
        )
        .bind(rt)
        .bind(name_pat.as_deref())
        .bind(code_pat.as_deref())
        .fetch_one(repo.pool())
        .await
        .map_err(|e| {
            IamCoreError::ExternalService(format!("count permission roots page failed: {e}"))
        })?;

        let rows = sqlx::query(
            r#"
                WITH RECURSIVE matched AS (
                    SELECT code, parent_code
                    FROM flare_iam_permissions
                    WHERE ($1::text IS NULL OR resource_type = $1)
                      AND ($2::text IS NULL OR lower(name) LIKE $2)
                      AND ($3::text IS NULL OR lower(code) LIKE $3)
                ),
                ancestors AS (
                    SELECT code, parent_code
                    FROM matched
                    UNION ALL
                    SELECT p.code, p.parent_code
                    FROM flare_iam_permissions p
                    JOIN ancestors a ON a.parent_code = p.code
                ),
                root_codes AS (
                    SELECT DISTINCT code AS root_code
                    FROM ancestors
                    WHERE parent_code IS NULL OR parent_code = ''
                ),
                paged AS (
                    SELECT p.code
                    FROM flare_iam_permissions p
                    WHERE (p.parent_code IS NULL OR p.parent_code = '')
                      AND p.code IN (SELECT root_code FROM root_codes)
                    ORDER BY p.sort_order ASC, p.code ASC
                    OFFSET $4
                    LIMIT $5
                )
                SELECT p.code, p.name, p.description, p.resource_type, p.parent_code, p.route_name, p.route_path,
                       p.component_path, p.icon, p.sort_order, p.visible, p.api_method, p.api_path
                FROM flare_iam_permissions p
                JOIN paged x ON x.code = p.code
                ORDER BY p.sort_order ASC, p.code ASC
                "#,
        )
        .bind(rt)
        .bind(name_pat.as_deref())
        .bind(code_pat.as_deref())
        .bind(offset)
        .bind(limit)
        .fetch_all(repo.pool())
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("list permission roots page failed: {e}")))?;
        (total, rows)
    };

    Ok((
        rows.iter()
            .map(|r| helpers::permission_dto_from_row(r, &resources_map))
            .collect(),
        total,
    ))
}

pub(crate) async fn list_permission_children_by_ancestor_codes<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    ancestor_codes: &[String],
) -> Result<Vec<PermissionDto>, IamCoreError> {
    if ancestor_codes.is_empty() {
        return Ok(Vec::new());
    }
    let resources_map = helpers::load_permission_resources_map(repo.pool()).await?;
    let rows = sqlx::query(
        r#"
            WITH RECURSIVE descendants AS (
                SELECT p.code, p.name, p.description, p.resource_type, p.parent_code, p.route_name, p.route_path,
                       p.component_path, p.icon, p.sort_order, p.visible, p.api_method, p.api_path
                FROM flare_iam_permissions p
                WHERE p.parent_code = ANY($1::text[])
                UNION ALL
                SELECT c.code, c.name, c.description, c.resource_type, c.parent_code, c.route_name, c.route_path,
                       c.component_path, c.icon, c.sort_order, c.visible, c.api_method, c.api_path
                FROM flare_iam_permissions c
                JOIN descendants d ON c.parent_code = d.code
            )
            SELECT code, name, description, resource_type, parent_code, route_name, route_path,
                   component_path, icon, sort_order, visible, api_method, api_path
            FROM descendants
            ORDER BY sort_order ASC, code ASC
            "#,
    )
    .bind(ancestor_codes)
    .fetch_all(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("list permission descendants failed: {e}")))?;
    Ok(rows
        .iter()
        .map(|r| helpers::permission_dto_from_row(r, &resources_map))
        .collect())
}

pub(crate) async fn upsert_permission<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    input: PermissionUpsertDto,
) -> Result<PermissionDto, IamCoreError> {
    let code = input.code.trim().to_lowercase();
    let name = input.name.trim().to_string();
    if code.is_empty() || name.is_empty() {
        return Err(IamCoreError::Validation(
            "permission code/name required".into(),
        ));
    }
    let description = input
        .description
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty());
    let resource_type = input
        .resource_type
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .unwrap_or("api");
    let parent_code = input
        .parent_code
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty());
    let route_name = input
        .route_name
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty());
    let route_path = input
        .route_path
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty());
    let component_path = input
        .component_path
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty());
    let icon = input
        .icon
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty());
    let sort_order = input.sort_order.unwrap_or(0);
    let visible = input.visible.unwrap_or(false);
    let api_method = input
        .api_method
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty());
    let api_path = input
        .api_path
        .as_deref()
        .map(str::trim)
        .filter(|x| !x.is_empty());
    let api_resources = input.api_resources;
    let mut tx = repo
        .pool()
        .begin()
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("begin tx failed: {e}")))?;
    let row = sqlx::query(
        r#"
            INSERT INTO flare_iam_permissions (
                code, name, description, resource_type, parent_code, route_name, route_path,
                component_path, icon, sort_order, visible, api_method, api_path
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
            ON CONFLICT (code) DO UPDATE
            SET name = EXCLUDED.name,
                description = EXCLUDED.description,
                resource_type = EXCLUDED.resource_type,
                parent_code = EXCLUDED.parent_code,
                route_name = EXCLUDED.route_name,
                route_path = EXCLUDED.route_path,
                component_path = EXCLUDED.component_path,
                icon = EXCLUDED.icon,
                sort_order = EXCLUDED.sort_order,
                visible = EXCLUDED.visible,
                api_method = EXCLUDED.api_method,
                api_path = EXCLUDED.api_path,
                updated_at = ms_now()
            RETURNING id, code, name, description, resource_type, parent_code, route_name, route_path,
                      component_path, icon, sort_order, visible, api_method, api_path
            "#,
    )
    .bind(code)
    .bind(name)
    .bind(description)
    .bind(resource_type)
    .bind(parent_code)
    .bind(route_name)
    .bind(route_path)
    .bind(component_path)
    .bind(icon)
    .bind(sort_order)
    .bind(visible)
    .bind(api_method)
    .bind(api_path)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("upsert permission failed: {e}")))?;
    let permission_row_id: String = row.get("id");
    let code_out: String = row.get("code");
    let mut api_resources_out = Vec::new();

    if !api_resources.is_empty() {
        sqlx::query(
            "DELETE FROM flare_iam_http_route_policies WHERE permission_id = $1 AND bypass = FALSE",
        )
        .bind(&permission_row_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            IamCoreError::ExternalService(format!("clear permission resources failed: {e}"))
        })?;

        let mut seen = HashSet::<String>::new();
        for it in api_resources {
            let method = it.method.trim().to_uppercase();
            let path_pattern = it.path_pattern.trim().to_string();
            if method.is_empty() || path_pattern.is_empty() {
                return Err(IamCoreError::Validation(
                    "api resource method/path_pattern required".into(),
                ));
            }
            let dedup_key = format!("{method}:{path_pattern}");
            if !seen.insert(dedup_key) {
                continue;
            }
            let inserted = sqlx::query(
                r#"
                    INSERT INTO flare_iam_http_route_policies (method, path_pattern, permission_id, obj, act, bypass, priority)
                    VALUES ($1, $2, $3, NULL, NULL, FALSE, $4)
                    ON CONFLICT (method, path_pattern) DO UPDATE
                    SET permission_id = EXCLUDED.permission_id,
                        obj = EXCLUDED.obj,
                        act = EXCLUDED.act,
                        bypass = FALSE,
                        priority = EXCLUDED.priority,
                        updated_at = ms_now()
                    RETURNING method, path_pattern, priority
                    "#,
            )
            .bind(&method)
            .bind(&path_pattern)
            .bind(&permission_row_id)
            .bind(it.priority)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| IamCoreError::ExternalService(format!("upsert permission resource failed: {e}")))?;
            api_resources_out.push(ApiResourceDto {
                method: inserted.get("method"),
                path_pattern: inserted.get("path_pattern"),
                priority: inserted.get("priority"),
            });
        }
    } else {
        let rr = sqlx::query(
            r#"
                SELECT method, path_pattern, priority
                FROM flare_iam_http_route_policies
                WHERE bypass = FALSE AND permission_id = $1
                ORDER BY priority DESC, method ASC, path_pattern ASC
                "#,
        )
        .bind(&permission_row_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| {
            IamCoreError::ExternalService(format!("load permission resources failed: {e}"))
        })?;
        api_resources_out = rr
            .into_iter()
            .map(|x| ApiResourceDto {
                method: x.get("method"),
                path_pattern: x.get("path_pattern"),
                priority: x.get("priority"),
            })
            .collect();
    }

    tx.commit()
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("commit tx failed: {e}")))?;
    Ok(PermissionDto {
        code: code_out,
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
        api_resources: api_resources_out,
    })
}

pub(crate) async fn delete_permission<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    code: &str,
) -> Result<(), IamCoreError> {
    helpers::invalidate_permission_users_cache_by_code(repo, code).await?;
    let code = code.trim();
    let mut tx = repo
        .pool()
        .begin()
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("begin tx failed: {e}")))?;
    if let Some((obj, act)) = helpers::permission_code_to_obj_act(code) {
        sqlx::query(
            "DELETE FROM flare_iam_http_route_policies WHERE bypass = FALSE AND permission_id IS NULL AND obj = $1 AND act = $2",
        )
        .bind(obj)
        .bind(act)
        .execute(&mut *tx)
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("delete permission resources failed: {e}")))?;
    }
    sqlx::query("DELETE FROM flare_iam_permissions WHERE code = $1")
        .bind(code)
        .execute(&mut *tx)
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("delete permission failed: {e}")))?;
    tx.commit()
        .await
        .map_err(|e| IamCoreError::ExternalService(format!("commit tx failed: {e}")))?;
    Ok(())
}

pub(crate) async fn list_tenant_pool_permissions<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
) -> Result<Vec<PermissionDto>, IamCoreError> {
    let resources_map = helpers::load_permission_resources_map(repo.pool()).await?;
    let rows = sqlx::query(
        r#"
            SELECT p.code, p.name, p.description, p.resource_type, p.parent_code, p.route_name, p.route_path,
                   p.component_path, p.icon, p.sort_order, p.visible, p.api_method, p.api_path
            FROM flare_iam_permissions p
            INNER JOIN flare_iam_tenant_permissions tp ON tp.permission_id = p.id AND tp.tenant_id = $1
            ORDER BY p.sort_order ASC, p.code ASC
            "#,
    )
    .bind(tenant_id)
    .fetch_all(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("list tenant pool permissions failed: {e}")))?;
    Ok(rows
        .iter()
        .map(|r| helpers::permission_dto_from_row(r, &resources_map))
        .collect())
}

pub(crate) async fn list_tenant_pool_permission_roots_page<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    page: usize,
    page_size: usize,
    keyword: Option<&str>,
    resource_type: Option<&str>,
) -> Result<(Vec<PermissionDto>, i64), IamCoreError> {
    let page = page.max(1);
    let page_size = page_size.clamp(1, 100);
    let offset = ((page - 1) * page_size) as i64;
    let limit = page_size as i64;
    let kw = keyword
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| format!("%{}%", x.to_lowercase()));
    let rt = resource_type.map(str::trim).filter(|x| !x.is_empty());
    let resources_map = helpers::load_permission_resources_map(repo.pool()).await?;
    let (total, rows) = if rt.is_none() && kw.is_none() {
        let total: i64 = sqlx::query_scalar(
            r#"
                SELECT COUNT(*)::bigint
                FROM flare_iam_permissions p
                INNER JOIN flare_iam_tenant_permissions tp ON tp.permission_id = p.id AND tp.tenant_id = $1
                WHERE p.parent_code IS NULL OR p.parent_code = ''
                "#,
        )
        .bind(tenant_id)
        .fetch_one(repo.pool())
        .await
        .map_err(|e| {
            IamCoreError::ExternalService(format!("count tenant pool permission roots page failed: {e}"))
        })?;

        let rows = sqlx::query(
            r#"
                SELECT p.code, p.name, p.description, p.resource_type, p.parent_code, p.route_name, p.route_path,
                       p.component_path, p.icon, p.sort_order, p.visible, p.api_method, p.api_path
                FROM flare_iam_permissions p
                INNER JOIN flare_iam_tenant_permissions tp ON tp.permission_id = p.id AND tp.tenant_id = $1
                WHERE p.parent_code IS NULL OR p.parent_code = ''
                ORDER BY p.sort_order ASC, p.code ASC
                OFFSET $2
                LIMIT $3
                "#,
        )
        .bind(tenant_id)
        .bind(offset)
        .bind(limit)
        .fetch_all(repo.pool())
        .await
        .map_err(|e| {
            IamCoreError::ExternalService(format!("list tenant pool permission roots page failed: {e}"))
        })?;
        (total, rows)
    } else {
        let total: i64 = sqlx::query_scalar(
            r#"
                WITH RECURSIVE matched AS (
                    SELECT p.code, p.parent_code
                    FROM flare_iam_permissions p
                    INNER JOIN flare_iam_tenant_permissions tp ON tp.permission_id = p.id AND tp.tenant_id = $1
                    WHERE ($2::text IS NULL OR p.resource_type = $2)
                      AND ($3::text IS NULL
                           OR lower(p.name) LIKE $3
                           OR lower(p.code) LIKE $3
                           OR lower(COALESCE(p.route_path, '')) LIKE $3)
                ),
                ancestors AS (
                    SELECT code, parent_code FROM matched
                    UNION ALL
                    SELECT p.code, p.parent_code
                    FROM flare_iam_permissions p
                    INNER JOIN flare_iam_tenant_permissions tp ON tp.permission_id = p.id AND tp.tenant_id = $1
                    JOIN ancestors a ON a.parent_code = p.code
                ),
                root_codes AS (
                    SELECT DISTINCT code AS root_code
                    FROM ancestors
                    WHERE parent_code IS NULL OR parent_code = ''
                )
                SELECT COUNT(*)::bigint
                FROM flare_iam_permissions p
                INNER JOIN flare_iam_tenant_permissions tp ON tp.permission_id = p.id AND tp.tenant_id = $1
                WHERE (p.parent_code IS NULL OR p.parent_code = '')
                  AND p.code IN (SELECT root_code FROM root_codes)
                "#,
        )
        .bind(tenant_id)
        .bind(rt)
        .bind(kw.as_deref())
        .fetch_one(repo.pool())
        .await
        .map_err(|e| {
            IamCoreError::ExternalService(format!("count tenant pool permission roots page failed: {e}"))
        })?;

        let rows = sqlx::query(
            r#"
                WITH RECURSIVE matched AS (
                    SELECT p.code, p.parent_code
                    FROM flare_iam_permissions p
                    INNER JOIN flare_iam_tenant_permissions tp ON tp.permission_id = p.id AND tp.tenant_id = $1
                    WHERE ($2::text IS NULL OR p.resource_type = $2)
                      AND ($3::text IS NULL
                           OR lower(p.name) LIKE $3
                           OR lower(p.code) LIKE $3
                           OR lower(COALESCE(p.route_path, '')) LIKE $3)
                ),
                ancestors AS (
                    SELECT code, parent_code FROM matched
                    UNION ALL
                    SELECT p.code, p.parent_code
                    FROM flare_iam_permissions p
                    INNER JOIN flare_iam_tenant_permissions tp ON tp.permission_id = p.id AND tp.tenant_id = $1
                    JOIN ancestors a ON a.parent_code = p.code
                ),
                root_codes AS (
                    SELECT DISTINCT code AS root_code
                    FROM ancestors
                    WHERE parent_code IS NULL OR parent_code = ''
                ),
                paged AS (
                    SELECT p.code
                    FROM flare_iam_permissions p
                    INNER JOIN flare_iam_tenant_permissions tp ON tp.permission_id = p.id AND tp.tenant_id = $1
                    WHERE (p.parent_code IS NULL OR p.parent_code = '')
                      AND p.code IN (SELECT root_code FROM root_codes)
                    ORDER BY p.sort_order ASC, p.code ASC
                    OFFSET $4
                    LIMIT $5
                )
                SELECT p.code, p.name, p.description, p.resource_type, p.parent_code, p.route_name, p.route_path,
                       p.component_path, p.icon, p.sort_order, p.visible, p.api_method, p.api_path
                FROM flare_iam_permissions p
                JOIN paged x ON x.code = p.code
                ORDER BY p.sort_order ASC, p.code ASC
                "#,
        )
        .bind(tenant_id)
        .bind(rt)
        .bind(kw.as_deref())
        .bind(offset)
        .bind(limit)
        .fetch_all(repo.pool())
        .await
        .map_err(|e| {
            IamCoreError::ExternalService(format!("list tenant pool permission roots page failed: {e}"))
        })?;
        (total, rows)
    };

    Ok((
        rows.iter()
            .map(|r| helpers::permission_dto_from_row(r, &resources_map))
            .collect(),
        total,
    ))
}

pub(crate) async fn list_tenant_pool_permission_children_by_ancestor_codes<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    tenant_id: &str,
    ancestor_codes: &[String],
) -> Result<Vec<PermissionDto>, IamCoreError> {
    if ancestor_codes.is_empty() {
        return Ok(Vec::new());
    }
    let resources_map = helpers::load_permission_resources_map(repo.pool()).await?;
    let rows = sqlx::query(
        r#"
            WITH RECURSIVE descendants AS (
                SELECT p.code, p.name, p.description, p.resource_type, p.parent_code, p.route_name, p.route_path,
                       p.component_path, p.icon, p.sort_order, p.visible, p.api_method, p.api_path
                FROM flare_iam_permissions p
                INNER JOIN flare_iam_tenant_permissions tp ON tp.permission_id = p.id AND tp.tenant_id = $2
                WHERE p.parent_code = ANY($1::text[])
                UNION ALL
                SELECT c.code, c.name, c.description, c.resource_type, c.parent_code, c.route_name, c.route_path,
                       c.component_path, c.icon, c.sort_order, c.visible, c.api_method, c.api_path
                FROM flare_iam_permissions c
                INNER JOIN flare_iam_tenant_permissions tp2 ON tp2.permission_id = c.id AND tp2.tenant_id = $2
                JOIN descendants d ON c.parent_code = d.code
            )
            SELECT code, name, description, resource_type, parent_code, route_name, route_path,
                   component_path, icon, sort_order, visible, api_method, api_path
            FROM descendants
            ORDER BY sort_order ASC, code ASC
            "#,
    )
    .bind(ancestor_codes)
    .bind(tenant_id)
    .fetch_all(repo.pool())
    .await
    .map_err(|e| {
        IamCoreError::ExternalService(format!("list tenant pool permission descendants failed: {e}"))
    })?;
    Ok(rows
        .iter()
        .map(|r| helpers::permission_dto_from_row(r, &resources_map))
        .collect())
}
