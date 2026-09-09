//! 多服务约定中反复出现的自定义头名（小写，与 HTTP/2 规范一致）。

use axum::http::HeaderName;

/// `X-Request-Id`：链路 / 日志关联。
pub const X_REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

/// `X-Tenant-Id`：多租户路由。
pub const X_TENANT_ID: HeaderName = HeaderName::from_static("x-tenant-id");

/// `X-Forwarded-For`：代理链上的客户端地址。
pub const X_FORWARDED_FOR: HeaderName = HeaderName::from_static("x-forwarded-for");
