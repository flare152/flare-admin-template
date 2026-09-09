//! 链式构建结构化错误（对齐 flare-core-base `error::builder::ErrorBuilder`）。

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
