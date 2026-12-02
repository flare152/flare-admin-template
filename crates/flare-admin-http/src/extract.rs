//! JWT / Bearer 与「HTTP 调用方」回调类型。
//!
//! 接入侧实现 [`TokenToCaller`]：校验 JWT 后返回 IAM 使用的 `user_sub`
//! 以及可选的 `tenant_id`（写入 access token claims，用于 RBAC 数据面自动限定租户）。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::http::{HeaderMap, StatusCode};
use flare_admin_kernel::Hs256AccessJwt;

pub type CallerFuture = Pin<Box<dyn Future<Output = Result<RbacJwtCaller, StatusCode>> + Send>>;
pub type CallerExtractor = Arc<dyn Fn(&HeaderMap) -> CallerFuture + Send + Sync>;
pub type TokenToCallerFuture =
    Pin<Box<dyn Future<Output = Result<RbacJwtCaller, StatusCode>> + Send>>;
pub type TokenToCaller = Arc<dyn Fn(String) -> TokenToCallerFuture + Send + Sync>;

/// 从 Bearer JWT 解析出的调用方：主体 + 可选租户（与 `flare_admin_kernel::AccessTokenClaims::tenant_id` 对齐）。
#[derive(Debug, Clone)]
pub struct RbacJwtCaller {
    pub user_sub: String,
    pub role: String,
    pub tenant_id: Option<String>,
}

/// `Authorization: Bearer <token>`，不含前缀或为空则 401。
pub fn bearer_token_from_headers(headers: &HeaderMap) -> Result<String, StatusCode> {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer ").map(str::trim))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or(StatusCode::UNAUTHORIZED)
}

/// 将异步 token 校验闭包接到 Axum RBAC 中间件所需的 [`CallerExtractor`]。
pub fn caller_extractor_from_bearer(validator: TokenToCaller) -> CallerExtractor {
    Arc::new(move |headers: &HeaderMap| {
        let validator = validator.clone();
        let token = bearer_token_from_headers(headers);
        Box::pin(async move {
            let token = token?;
            validator(token).await
        })
    })
}

/// 构造 RBAC 默认 JWT caller extractor：仅从 Bearer JWT 解析 `sub/role/tenant_id`。
pub fn hs256_caller_extractor(jwt: Arc<Hs256AccessJwt>) -> CallerExtractor {
    caller_extractor_from_bearer(Arc::new(move |token: String| {
        let jwt = jwt.clone();
        Box::pin(async move {
            let claims = jwt.validate(&token).map_err(|_| StatusCode::UNAUTHORIZED)?;
            let tenant_id = claims.tenant_id_trimmed().map(str::to_string);
            Ok(RbacJwtCaller {
                user_sub: claims.sub,
                role: claims.role,
                tenant_id,
            })
        })
    }))
}
