use crate::IamCoreError;
use crate::domain::PermissionCode;
use crate::domain::cache::PermissionCache;
use crate::domain::dto::HttpRoutePolicy;
use sqlx::PgPool;
use sqlx::Row;
use sqlx::postgres::PgRow;

use super::SqlxIamRepository;

pub(crate) fn http_route_policy_from_row(r: &PgRow) -> HttpRoutePolicy {
    let method: String = r.get("method");
    let path_pattern: String = r.get("path_pattern");
    let permission_id: Option<String> = r
        .try_get::<Option<String>, _>("permission_id")
        .ok()
        .flatten();
    let code_join: String = r
        .try_get::<Option<String>, _>("permission_code_from_join")
        .ok()
        .flatten()
        .unwrap_or_default();
    let obj: String = r.get("obj");
    let act: String = r.get("act");
    let bypass: bool = r.get("bypass");
    let priority: i32 = r.get("priority");

    let mut permission_code = if code_join.trim().is_empty() {
        None
    } else {
        Some(code_join)
    };
    if permission_code.is_none() && !obj.trim().is_empty() && !act.trim().is_empty() {
        permission_code = PermissionCode::from_obj_act(&obj, &act)
            .ok()
            .map(|c| c.as_str().to_string());
    }

    HttpRoutePolicy {
        method,
        path_pattern,
        permission_id,
        permission_code,
        obj,
        act,
        bypass,
        priority,
    }
}

/// 启动时从数据库读取 HTTP 路由权限策略，供 Axum 中间件载入内存。
pub async fn load_http_route_policies(pool: &PgPool) -> Result<Vec<HttpRoutePolicy>, IamCoreError> {
    let rows = sqlx::query(
        r#"
        SELECT h.method,
               h.path_pattern,
               h.permission_id::text AS permission_id,
               p.code AS permission_code_from_join,
               COALESCE(h.obj, '') AS obj,
               COALESCE(h.act, '') AS act,
               h.bypass,
               h.priority
        FROM flare_iam_http_route_policies h
        LEFT JOIN flare_iam_permissions p ON p.id = h.permission_id
        ORDER BY h.priority DESC, length(h.path_pattern) DESC, h.method ASC, h.path_pattern ASC
        "#,
    )
    .fetch_all(pool)
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("load route policies failed: {e}")))?;

    Ok(rows
        .into_iter()
        .map(|r| http_route_policy_from_row(&r))
        .collect())
}

pub(crate) async fn list_http_route_policies<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
) -> Result<Vec<HttpRoutePolicy>, IamCoreError> {
    load_http_route_policies(repo.pool()).await
}

pub(crate) async fn upsert_http_route_policy<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    method: &str,
    path_pattern: &str,
    permission_id: Option<&str>,
    obj: Option<&str>,
    act: Option<&str>,
    bypass: bool,
    priority: i32,
) -> Result<HttpRoutePolicy, IamCoreError> {
    let permission_id_bind: Option<String> = if bypass {
        None
    } else {
        match permission_id.map(str::trim).filter(|s| !s.is_empty()) {
            None => None,
            Some(s) => {
                if !flare_admin_kernel::is_decimal_id_string(s) {
                    return Err(IamCoreError::Validation(
                        "permission_id must be a decimal id string".into(),
                    ));
                }
                Some(s.to_string())
            }
        }
    };

    let (bind_obj, bind_act): (Option<&str>, Option<&str>) =
        if bypass || permission_id_bind.is_some() {
            (None, None)
        } else {
            (
                obj.map(str::trim).filter(|x| !x.is_empty()),
                act.map(str::trim).filter(|x| !x.is_empty()),
            )
        };

    let row = sqlx::query(
        r#"
            INSERT INTO flare_iam_http_route_policies (method, path_pattern, permission_id, obj, act, bypass, priority)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            ON CONFLICT (method, path_pattern) DO UPDATE
            SET permission_id = EXCLUDED.permission_id,
                obj = EXCLUDED.obj,
                act = EXCLUDED.act,
                bypass = EXCLUDED.bypass,
                priority = EXCLUDED.priority,
                updated_at = ms_now()
            RETURNING method, path_pattern,
                permission_id::text AS permission_id,
                (SELECT p.code FROM flare_iam_permissions p WHERE p.id = flare_iam_http_route_policies.permission_id) AS permission_code_from_join,
                COALESCE(obj, '') AS obj,
                COALESCE(act, '') AS act,
                bypass,
                priority
            "#,
    )
    .bind(method)
    .bind(path_pattern)
    .bind(permission_id_bind)
    .bind(bind_obj)
    .bind(bind_act)
    .bind(bypass)
    .bind(priority)
    .fetch_one(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("upsert route policy failed: {e}")))?;

    Ok(http_route_policy_from_row(&row))
}

pub(crate) async fn delete_http_route_policy<C: PermissionCache>(
    repo: &SqlxIamRepository<C>,
    method: &str,
    path_pattern: &str,
) -> Result<(), IamCoreError> {
    sqlx::query(
        "DELETE FROM flare_iam_http_route_policies WHERE method = $1 AND path_pattern = $2",
    )
    .bind(method)
    .bind(path_pattern)
    .execute(repo.pool())
    .await
    .map_err(|e| IamCoreError::ExternalService(format!("delete route policy failed: {e}")))?;
    Ok(())
}
