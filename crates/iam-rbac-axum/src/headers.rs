//! 基于 Header 的 RBAC 便捷封装（租户上下文以 JWT 为准，勿用头覆盖）。
//!
//! 若仅需从请求头读取原始 `X-Tenant-Id` 文本，见 [`iam_core::middleware::tenant_id_from_headers`]。

use axum::http::HeaderMap;
use iam_core::IamCoreError;
use iam_rbac_core::application::IamService;
use iam_rbac_core::domain::repository::IamRepository;
use iam_rbac_core::guards as iam_guards;

pub use iam_core::middleware::tenant_id_from_headers;

/// 要求当前请求头带合法租户，并按 `obj`/`act` 走 [`IamService::ensure_permission`]。
pub async fn ensure_permission_from_headers<R: IamRepository>(
    headers: &HeaderMap,
    service: &IamService<R>,
    user_sub: &str,
    obj: &str,
    act: &str,
) -> Result<(), IamCoreError> {
    let tenant_id = tenant_id_from_headers(headers)?;
    iam_guards::ensure_permission(service, tenant_id, user_sub, obj, act).await
}
