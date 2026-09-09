//! 统一错误根类型：简写变体 + flare 风格的 [`super::localized::IamLocalizedError`]。

use axum::http::StatusCode;
use thiserror::Error;

use super::code::IamErrorCode;
use super::localized::IamLocalizedError;

/// 供 `iam-core`（JWT、密码学）及上层 `iam-rbac-*` 共用的错误根类型。
///
/// - **简写变体**（`Validation` / `Unauthorized` / …）：兼容既有调用点。
/// - **`Localized`**：稳定错误码、可选 `details`/`params`、时间戳，便于与 flare 系 API 对齐。
#[derive(Debug, Clone, Error)]
pub enum IamCoreError {
    #[error(transparent)]
    Localized(#[from] IamLocalizedError),
    #[error("validation failed: {0}")]
    Validation(String),
    /// 登录失败等场景：勿区分「用户不存在」与「密码错误」，避免枚举账号。
    #[error("unauthorized")]
    Unauthorized,
    #[error("external service error: {0}")]
    ExternalService(String),
    #[error("cryptography error: {0}")]
    Cryptography(String),
}

impl IamCoreError {
    /// 映射为 HTTP 状态码（Axum / 网关可直接使用）。
    pub fn http_status(&self) -> StatusCode {
        match self {
            IamCoreError::Localized(l) => l.code.http_status(),
            IamCoreError::Validation(_) => StatusCode::BAD_REQUEST,
            IamCoreError::Unauthorized => StatusCode::UNAUTHORIZED,
            IamCoreError::Cryptography(_) | IamCoreError::ExternalService(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        }
    }

    /// 推断或读取稳定错误码（简写变体映射到与 flare 对齐的默认码）。
    pub fn error_code(&self) -> IamErrorCode {
        match self {
            IamCoreError::Localized(l) => l.code,
            IamCoreError::Validation(_) => IamErrorCode::InvalidParameter,
            IamCoreError::Unauthorized => IamErrorCode::AuthenticationFailed,
            IamCoreError::ExternalService(_) => IamErrorCode::ServiceUnavailable,
            IamCoreError::Cryptography(_) => IamErrorCode::InternalError,
        }
    }

    /// 若为结构化错误则返回其引用。
    pub fn as_localized(&self) -> Option<&IamLocalizedError> {
        match self {
            IamCoreError::Localized(l) => Some(l),
            _ => None,
        }
    }

    /// 统一转为可序列化载荷（简写变体会合成对应的码与 reason）。
    pub fn to_localized(&self) -> IamLocalizedError {
        match self {
            IamCoreError::Localized(l) => l.clone(),
            IamCoreError::Validation(msg) => {
                IamLocalizedError::new(IamErrorCode::InvalidParameter, msg.clone())
            }
            IamCoreError::Unauthorized => {
                IamLocalizedError::new(IamErrorCode::AuthenticationFailed, "unauthorized")
            }
            IamCoreError::ExternalService(msg) => {
                IamLocalizedError::new(IamErrorCode::ServiceUnavailable, msg.clone())
            }
            IamCoreError::Cryptography(msg) => {
                IamLocalizedError::new(IamErrorCode::InternalError, "cryptography error")
                    .with_details(msg.clone())
            }
        }
    }

    /// 人类可读原因（不含错误码前缀）。
    pub fn reason(&self) -> &str {
        match self {
            IamCoreError::Localized(l) => l.reason.as_str(),
            IamCoreError::Validation(s) => s.as_str(),
            IamCoreError::Unauthorized => "unauthorized",
            IamCoreError::ExternalService(s) => s.as_str(),
            IamCoreError::Cryptography(s) => s.as_str(),
        }
    }
}

impl From<jsonwebtoken::errors::Error> for IamCoreError {
    fn from(value: jsonwebtoken::errors::Error) -> Self {
        Self::Localized(
            IamLocalizedError::new(IamErrorCode::TokenInvalid, "invalid or expired token")
                .with_details(value.to_string()),
        )
    }
}
