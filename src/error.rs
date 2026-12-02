use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::{Value, json};

pub type ApiResult<T = Value> = Result<Json<Envelope<T>>, ApiError>;
#[derive(Serialize)]
pub struct Envelope<T> {
    pub code: u16,
    pub data: T,
}
pub fn ok<T: Serialize>(data: T) -> ApiResult<T> {
    Ok(Json(Envelope { code: 200, data }))
}
#[derive(Clone, Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
    pub fault: Option<flare_admin_kernel::fault::Fault>,
}
impl ApiError {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            fault: None,
        }
    }
    pub fn bad(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message.into())
    }
    pub fn unauthorized() -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "登录已失效，请重新登录")
    }
    pub fn forbidden() -> Self {
        Self::new(StatusCode::FORBIDDEN, "没有访问权限")
    }
    pub fn missing() -> Self {
        Self::new(StatusCode::NOT_FOUND, "记录不存在或不属于当前租户")
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({"code":self.status.as_u16(),"data":null,"message":self.message,"error":self.fault})),
        )
            .into_response()
    }
}
impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        if let sqlx::Error::Database(ref d) = e {
            if d.is_unique_violation() {
                return Self::new(StatusCode::CONFLICT, "编码或名称已存在");
            }
            if d.is_foreign_key_violation() {
                return Self::bad("记录仍被引用或关联记录不存在");
            }
        }
        tracing::error!(error = %e, "database operation failed");
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "服务暂不可用")
    }
}
impl From<flare_admin_iam::IamCoreError> for ApiError {
    fn from(e: flare_admin_iam::IamCoreError) -> Self {
        Self::new(flare_admin_http::error::iam_status(&e), e.to_string())
    }
}
pub fn required(s: &str, name: &str, max: usize) -> Result<(), ApiError> {
    if s.trim().is_empty() || s.chars().count() > max {
        return Err(ApiError::bad(format!(
            "{name}不能为空且不能超过 {max} 个字符"
        )));
    }
    Ok(())
}

impl From<flare_admin_kernel::Error> for ApiError {
    fn from(e: flare_admin_kernel::Error) -> Self {
        use flare_admin_kernel::Error::*;
        if let Business(fault) = e {
            use flare_admin_kernel::fault::FaultKind;
            let status = match fault.kind {
                FaultKind::Authentication => StatusCode::UNAUTHORIZED,
                FaultKind::Validation => StatusCode::BAD_REQUEST,
                FaultKind::Conflict => StatusCode::CONFLICT,
                FaultKind::NotFound => StatusCode::NOT_FOUND,
                FaultKind::Forbidden => StatusCode::FORBIDDEN,
                FaultKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            };
            return Self {
                status,
                message: fault.message_key.into(),
                fault: Some(fault),
            };
        }
        let status = match &e {
            Business(_) => unreachable!(),
            Unauthorized => StatusCode::UNAUTHORIZED,
            Forbidden => StatusCode::FORBIDDEN,
            RateLimited => StatusCode::TOO_MANY_REQUESTS,
            Validation(_) => StatusCode::BAD_REQUEST,
            NotFound => StatusCode::NOT_FOUND,
            Conflict(_) => StatusCode::CONFLICT,
            Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        };
        Self::new(status, e.to_string())
    }
}
