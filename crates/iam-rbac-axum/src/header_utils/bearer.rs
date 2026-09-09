//! Bearer 访问令牌：从 `Authorization` 头解析。

use axum::http::{HeaderMap, StatusCode};

/// 从 `Authorization: Bearer <token>` 解析 token；失败时返回 `401`。
pub fn extract_bearer(headers: &HeaderMap) -> Result<String, StatusCode> {
    let auth_header = headers
        .get(axum::http::header::AUTHORIZATION)
        .ok_or(StatusCode::UNAUTHORIZED)?
        .to_str()
        .map_err(|_| StatusCode::UNAUTHORIZED)?;

    auth_header
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or(StatusCode::UNAUTHORIZED)
}
