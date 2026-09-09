//! 稳定错误码与类别（数值区间与语义对齐 flare-core-base `error::code`）。

use axum::http::StatusCode;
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

    /// 映射为 HTTP 状态码（与 flare 系「HTTP 语义码」习惯一致：`PermissionDenied` → 403 等）。
    pub const fn http_status(self) -> StatusCode {
        match self {
            Self::AuthenticationFailed | Self::TokenInvalid | Self::TokenExpired => {
                StatusCode::UNAUTHORIZED
            }
            Self::AuthenticationExpired => StatusCode::UNAUTHORIZED,
            Self::PermissionDenied => StatusCode::FORBIDDEN,
            Self::InvalidParameter | Self::BadRequest => StatusCode::BAD_REQUEST,
            Self::ServiceUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::InternalError | Self::DatabaseError => StatusCode::INTERNAL_SERVER_ERROR,
        }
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
