//! 通用请求头读取：去首尾空白，区分「缺省」与「空字符串」。

use axum::http::{HeaderMap, HeaderName, StatusCode};

use iam_core::IamCoreError;

use super::known::X_TENANT_ID;

/// 读取单个头并 `trim`；缺失或空则 `None`。
pub fn trimmed_header(headers: &HeaderMap, name: &HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// 同 [`trimmed_header`]，缺失或空时返回 `400 Bad Request`（可按路由改为 `422` 等）。
pub fn required_trimmed_header(
    headers: &HeaderMap,
    name: &HeaderName,
) -> Result<String, StatusCode> {
    trimmed_header(headers, name).ok_or(StatusCode::BAD_REQUEST)
}

/// 从请求头读取租户 ID（`X-Tenant-Id`）；缺失或非法空白则返回校验错误。
///
/// **注意**：多租户鉴权与数据隔离应以 **JWT `tenant_id` claim** 为准；本函数不应用于覆盖或替代 token 中的租户上下文。
pub fn tenant_id_from_headers(headers: &HeaderMap) -> Result<&str, IamCoreError> {
    headers
        .get(&X_TENANT_ID)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| IamCoreError::Validation("x-tenant-id required".into()))
}
