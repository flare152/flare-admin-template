//! IAM 基础层错误处理（结构对齐 flare-im-server-runtime-base `error` 模块）。
//!
//! 参考实现路径：`flare-im-server-runtime/flare-im-server-runtime-base/src/error`（`code` / `localized` / `builder` + 统一枚举）。
//!
//! 本 crate 在 flare 风格之上保留 [`IamCoreError::Validation`] 等简写变体，避免 `rbac`、`rbac_sqlx`、`rbac_axum` 模块的大量调用点一次性重写。

mod builder {
    //! 链式构建结构化错误（对齐 flare-im-server-runtime-base `error::builder::ErrorBuilder`）。

    use std::collections::HashMap;

    use super::code::IamErrorCode;
    use super::localized::IamLocalizedError;

    /// 构建 [`IamLocalizedError`]；链式收尾为 [`IamCoreError`] 请使用 [`IamErrorBuilder::build_error`](crate::error::IamErrorBuilder::build_error)（在 `error` 模块根上实现，对齐 flare `ErrorBuilder::build_error`）。
    pub struct IamErrorBuilder {
        code: IamErrorCode,
        reason: String,
        details: Option<String>,
        params: Option<HashMap<String, String>>,
    }

    impl IamErrorBuilder {
        pub fn new(code: IamErrorCode, reason: impl Into<String>) -> Self {
            Self {
                code,
                reason: reason.into(),
                details: None,
                params: None,
            }
        }

        #[must_use]
        pub fn details(mut self, details: impl Into<String>) -> Self {
            self.details = Some(details.into());
            self
        }

        #[must_use]
        pub fn param(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
            self.params
                .get_or_insert_with(HashMap::new)
                .insert(key.into(), value.into());
            self
        }

        pub fn build(self) -> IamLocalizedError {
            IamLocalizedError {
                code: self.code,
                reason: self.reason,
                details: self.details,
                params: self.params,
                timestamp: chrono::Utc::now(),
            }
        }
    }
}
mod code {
    //! 稳定错误码与类别（数值区间与语义对齐 flare-im-server-runtime-base `error::code`）。

    use serde::{Deserialize, Serialize};
    use std::fmt;

    /// IAM 基础层错误码（子集；与 flare `ErrorCode` 中同名项数值一致，便于跨系统对齐与日志检索）。
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "SCREAMING_SNAKE_CASE")]
    #[repr(u32)]
    pub enum IamErrorCode {
        // 认证 (2000–2999)
        AuthenticationFailed = 2000,
        AuthenticationExpired = 2001,
        PermissionDenied = 2004,
        TokenInvalid = 2005,
        TokenExpired = 2006,

        // 系统 (6000–6999)
        InternalError = 6000,
        ServiceUnavailable = 6001,
        DatabaseError = 6004,

        // 通用 / 参数 (9000–9999)
        InvalidParameter = 9001,
        BadRequest = 9005,
    }

    impl fmt::Display for IamErrorCode {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "{}", self.as_str())
        }
    }

    impl IamErrorCode {
        #[inline]
        pub const fn as_u32(self) -> u32 {
            self as u32
        }

        pub fn from_u32(code: u32) -> Option<Self> {
            match code {
                2000 => Some(Self::AuthenticationFailed),
                2001 => Some(Self::AuthenticationExpired),
                2004 => Some(Self::PermissionDenied),
                2005 => Some(Self::TokenInvalid),
                2006 => Some(Self::TokenExpired),
                6000 => Some(Self::InternalError),
                6001 => Some(Self::ServiceUnavailable),
                6004 => Some(Self::DatabaseError),
                9001 => Some(Self::InvalidParameter),
                9005 => Some(Self::BadRequest),
                _ => None,
            }
        }

        pub const fn as_str(self) -> &'static str {
            match self {
                Self::AuthenticationFailed => "AUTHENTICATION_FAILED",
                Self::AuthenticationExpired => "AUTHENTICATION_EXPIRED",
                Self::PermissionDenied => "PERMISSION_DENIED",
                Self::TokenInvalid => "TOKEN_INVALID",
                Self::TokenExpired => "TOKEN_EXPIRED",
                Self::InternalError => "INTERNAL_ERROR",
                Self::ServiceUnavailable => "SERVICE_UNAVAILABLE",
                Self::DatabaseError => "DATABASE_ERROR",
                Self::InvalidParameter => "INVALID_PARAMETER",
                Self::BadRequest => "BAD_REQUEST",
            }
        }

        pub const fn category(self) -> IamErrorCategory {
            match self.as_u32() {
                2000..=2999 => IamErrorCategory::Authentication,
                6000..=6999 => IamErrorCategory::System,
                _ => IamErrorCategory::General,
            }
        }

        pub const fn is_retryable(self) -> bool {
            matches!(self, Self::ServiceUnavailable)
        }
    }

    /// 错误类别（与 flare `ErrorCategory` 分组方式一致）。
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "SCREAMING_SNAKE_CASE")]
    pub enum IamErrorCategory {
        Authentication,
        System,
        General,
    }

    impl fmt::Display for IamErrorCategory {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::Authentication => write!(f, "AUTHENTICATION"),
                Self::System => write!(f, "SYSTEM"),
                Self::General => write!(f, "GENERAL"),
            }
        }
    }
}
mod iam_error {
    //! 统一错误根类型：简写变体 + flare 风格的 [`super::localized::IamLocalizedError`]。

    use thiserror::Error;

    use super::code::IamErrorCode;
    use super::localized::IamLocalizedError;

    /// 供 crate 根（JWT、密码学）及 `rbac`、`rbac_sqlx`、`rbac_axum` 模块共用的错误根类型。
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
        #[error("error.auth.failed")]
        Unauthorized,
        #[error("external service error: {0}")]
        ExternalService(String),
        #[error("cryptography error: {0}")]
        Cryptography(String),
    }

    impl IamCoreError {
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
                    IamLocalizedError::new(IamErrorCode::AuthenticationFailed, "error.auth.failed")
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
                IamCoreError::Unauthorized => "error.auth.failed",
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
}
mod localized {
    //! 可序列化的「带码」错误载荷（对齐 flare-im-server-runtime-base `error::localized::LocalizedError`）。

    use super::code::{IamErrorCategory, IamErrorCode};
    use serde::{Deserialize, Serialize};
    use std::collections::HashMap;
    use std::fmt;

    /// 带稳定错误码、可选详情与参数的结构化错误（用于 API 响应、日志与国际化 key）。
    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct IamLocalizedError {
        pub code: IamErrorCode,
        pub reason: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub details: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub params: Option<HashMap<String, String>>,
        #[serde(with = "chrono::serde::ts_milliseconds")]
        pub timestamp: chrono::DateTime<chrono::Utc>,
    }

    impl IamLocalizedError {
        pub fn new(code: IamErrorCode, reason: impl Into<String>) -> Self {
            Self {
                code,
                reason: reason.into(),
                details: None,
                params: None,
                timestamp: chrono::Utc::now(),
            }
        }

        #[must_use]
        pub fn with_details(mut self, details: impl Into<String>) -> Self {
            self.details = Some(details.into());
            self
        }

        #[must_use]
        pub fn with_params(mut self, params: HashMap<String, String>) -> Self {
            self.params = Some(params);
            self
        }

        #[must_use]
        pub fn with_param(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
            if self.params.is_none() {
                self.params = Some(HashMap::new());
            }
            if let Some(ref mut params) = self.params {
                params.insert(key.into(), value.into());
            }
            self
        }

        #[inline]
        pub const fn code_value(&self) -> u32 {
            self.code.as_u32()
        }

        #[inline]
        pub const fn code_str(&self) -> &'static str {
            self.code.as_str()
        }

        #[inline]
        pub const fn category(&self) -> IamErrorCategory {
            self.code.category()
        }

        #[inline]
        pub const fn is_retryable(&self) -> bool {
            self.code.is_retryable()
        }
    }

    impl fmt::Display for IamLocalizedError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "{}: {}", self.code.as_str(), self.reason)
        }
    }

    impl std::error::Error for IamLocalizedError {}
}

pub use builder::IamErrorBuilder;
pub use code::{IamErrorCategory, IamErrorCode};
pub use iam_error::IamCoreError;
pub use localized::IamLocalizedError;

/// 与 flare `error::Result<T>` 命名风格一致的别名。
pub type IamResult<T> = core::result::Result<T, IamCoreError>;

impl IamErrorBuilder {
    /// 构建带稳定错误码的 [`IamCoreError::Localized`]（对应 flare `ErrorBuilder::build_error`）。
    pub fn build_error(self) -> IamCoreError {
        IamCoreError::Localized(self.build())
    }
}
