//! 内存中的 HTTP 路由策略表匹配逻辑（与 DB `flare_iam_http_route_policies` 加载结构对应）。
//!
//! - [`http_route_path_matches`]：单一 pattern 与真实 path 是否命中。
//! - [`match_required_permission`]：在同一 method 下按 priority + 模式特异度选出唯一策略，得到待校验权限码或遗留 obj/act。

use axum::http::Method;
use flare_admin_iam::domain::dto::HttpRoutePolicy;

/// 命中非 `bypass` 策略时，中间件侧需要的校验目标。
#[derive(Debug)]
pub enum MatchedRoutePermission {
    PermissionCode(String),
    ObjAct(String, String),
}

/// 路径匹配规则：
/// - 完全相等；
/// - 以 `*` 结尾：前缀匹配；
/// - 含 `/*/`：单路径段占位（如 `/rbac/tenants/*/permissions`）。
pub fn http_route_path_matches(path: &str, pattern: &str) -> bool {
    if pattern.contains("/*/") {
        let parts: Vec<&str> = pattern.split("/*/").collect();
        if parts.len() != 2 {
            return false;
        }
        let prefix = parts[0];
        let suffix = parts[1];
        let prefix_slash = format!("{prefix}/");
        if !path.starts_with(&prefix_slash) {
            return false;
        }
        let rest = &path[prefix_slash.len()..];
        let suffix_with_slash = format!("/{suffix}");
        if !rest.ends_with(&suffix_with_slash) {
            return false;
        }
        let mid_len = rest.len().saturating_sub(suffix_with_slash.len());
        let mid = &rest[..mid_len];
        !mid.is_empty() && !mid.contains('/')
    } else if pattern.ends_with('*') && !pattern.is_empty() {
        let prefix = &pattern[..pattern.len() - 1];
        path.starts_with(prefix)
    } else {
        path == pattern
    }
}

fn pattern_specificity(pattern: &str) -> i32 {
    if pattern.contains("/*/") {
        1_500_000 + pattern.len() as i32
    } else if pattern.ends_with('*') {
        1_000_000 + pattern.len() as i32
    } else {
        2_000_000 + pattern.len() as i32
    }
}

/// `None`：未命中策略或命中 **bypass**，中间件放行不做 IAM 校验。
/// `Some(Err)`：策略要求校验但未配置合法 permission_code/obj/act，视为服务端配置错误。
pub fn match_required_permission(
    method: &Method,
    path: &str,
    policies: &[HttpRoutePolicy],
) -> Option<Result<MatchedRoutePermission, ()>> {
    let m = method.as_str();
    let mut matched: Vec<&HttpRoutePolicy> = policies
        .iter()
        .filter(|p| {
            (p.method == "*" || p.method.eq_ignore_ascii_case(m))
                && http_route_path_matches(path, &p.path_pattern)
        })
        .collect();
    if matched.is_empty() {
        return None;
    }
    matched.sort_by(|a, b| {
        let ka = (a.priority, pattern_specificity(&a.path_pattern));
        let kb = (b.priority, pattern_specificity(&b.path_pattern));
        kb.cmp(&ka)
    });
    let p = matched[0];
    if p.bypass {
        return None;
    }
    if let Some(ref c) = p.permission_code {
        let t = c.trim();
        if !t.is_empty() {
            return Some(Ok(MatchedRoutePermission::PermissionCode(t.to_string())));
        }
    }
    if p.obj.trim().is_empty() || p.act.trim().is_empty() {
        return Some(Err(()));
    }
    Some(Ok(MatchedRoutePermission::ObjAct(
        p.obj.clone(),
        p.act.clone(),
    )))
}
