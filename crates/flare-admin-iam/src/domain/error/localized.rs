//! 可序列化的「带码」错误载荷（对齐 flare-core-base `error::localized::LocalizedError`）。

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
