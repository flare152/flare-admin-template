//! 统一 HTTP JSON 响应（对齐 `flare-im-server-runtime-transport` `http::response::ApiResponse` 形态）。
//!
//! 设计参考：`flare-im-server-runtime/flare-im-server-runtime-transport/src/http/response/mod.rs`。
//!
//! - **成功**：`code == 200`，`data` 有值，`reason` / `message` 省略。
//! - **失败**：`code != 200`（常用 HTTP 状态数值，如 400 / 401 / 500），`reason` 为机器可读摘要，`message` 为对人说明；可选 `error` 携带 i18n 词典 key 与插值参数。

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use flare_admin_iam::IamCoreError;
use flare_admin_iam::IamLocalizedError;

/// 错误响应中供前端做 i18n 的扩展载荷（`message_key` 对齐 [`flare_admin_iam::IamErrorCode::as_str`]）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiErrorI18n {
    /// 前端词典 key（如 `INVALID_PARAMETER`）。
    pub message_key: String,
    pub error_code: u32,
    pub category: String,
    #[serde(with = "chrono::serde::ts_milliseconds")]
    pub timestamp: chrono::DateTime<chrono::Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<HashMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
}

impl From<&IamLocalizedError> for ApiErrorI18n {
    fn from(l: &IamLocalizedError) -> Self {
        Self {
            message_key: l.code_str().to_string(),
            error_code: l.code_value(),
            category: l.category().to_string(),
            timestamp: l.timestamp,
            params: l.params.clone(),
            details: l.details.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ApiResponse<T> {
    /// `200` 表示成功；其余表示失败（与 HTTP 语义码对齐，便于网关与客户端统一处理）。
    pub code: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    /// 错误时的简短原因标识（flare 中对应 `reason`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// 错误时的详细说明（flare 中对应 `message`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// 追踪 ID（flare 字段名 `track`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    /// 稳定错误码与插值参数（扩展；成功时为 `None`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ApiErrorI18n>,
}

impl<T> ApiResponse<T> {
    pub fn success(data: T) -> Self {
        Self {
            code: 200,
            data: Some(data),
            reason: None,
            message: None,
            track: None,
            error: None,
        }
    }

    /// 创建错误响应（与 flare `ApiResponse::error` 签名一致：`code` + `reason` + `message`）。
    pub fn error(code: i32, reason: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code,
            data: None,
            reason: Some(reason.into()),
            message: Some(message.into()),
            track: None,
            error: None,
        }
    }

    pub fn error_with_track(
        code: i32,
        reason: impl Into<String>,
        message: impl Into<String>,
        track: impl Into<String>,
    ) -> Self {
        Self {
            code,
            data: None,
            reason: Some(reason.into()),
            message: Some(message.into()),
            track: Some(track.into()),
            error: None,
        }
    }

    #[inline]
    pub fn is_success(&self) -> bool {
        self.code == 200
    }

    #[inline]
    pub fn is_error(&self) -> bool {
        self.code != 200
    }

    pub fn with_track(mut self, track: impl Into<String>) -> Self {
        self.track = Some(track.into());
        self
    }

    /// 兼容旧调用方命名（等同于 [`Self::with_track`]）。
    pub fn with_trace_id(self, trace_id: String) -> Self {
        self.with_track(trace_id)
    }
}

impl<T> From<IamCoreError> for ApiResponse<T> {
    fn from(err: IamCoreError) -> Self {
        let http_code =
            crate::interface::http::guard::rbac::error::iam_status(&err).as_u16() as i32;
        let loc = err.to_localized();
        let reason_key = loc.code_str().to_string();
        let message = loc
            .details
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| loc.reason.clone());
        Self {
            code: http_code,
            data: None,
            reason: Some(reason_key),
            message: Some(message),
            track: None,
            error: Some(ApiErrorI18n::from(&loc)),
        }
    }
}
