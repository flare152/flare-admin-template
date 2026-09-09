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
#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);
impl ApiError {
    pub fn bad(message: impl Into<String>) -> Self {
        Self(StatusCode::BAD_REQUEST, message.into())
    }
    pub fn unauthorized() -> Self {
        Self(StatusCode::UNAUTHORIZED, "登录已失效，请重新登录".into())
    }
    pub fn forbidden() -> Self {
        Self(StatusCode::FORBIDDEN, "没有访问权限".into())
    }
    pub fn missing() -> Self {
        Self(StatusCode::NOT_FOUND, "记录不存在或不属于当前租户".into())
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.0,
            Json(json!({"code":self.0.as_u16(),"data":null,"message":self.1})),
        )
            .into_response()
    }
}
impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        if let sqlx::Error::Database(ref d) = e {
            if d.is_unique_violation() {
                return Self(StatusCode::CONFLICT, "编码或名称已存在".into());
            }
            if d.is_foreign_key_violation() {
                return Self::bad("记录仍被引用或关联记录不存在");
            }
        }
        tracing::error!(error = %e, "database operation failed");
        Self(StatusCode::INTERNAL_SERVER_ERROR, "服务暂不可用".into())
    }
}
impl From<iam_core::IamCoreError> for ApiError {
    fn from(e: iam_core::IamCoreError) -> Self {
        Self(iam_rbac_axum::error::iam_status(&e), e.to_string())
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

impl From<flare_kernel::Error> for ApiError {
    fn from(e: flare_kernel::Error) -> Self {
        use flare_kernel::Error::*;
        let status = match &e {
            Unauthorized => StatusCode::UNAUTHORIZED,
            Forbidden => StatusCode::FORBIDDEN,
            RateLimited => StatusCode::TOO_MANY_REQUESTS,
            Validation(_) => StatusCode::BAD_REQUEST,
            NotFound => StatusCode::NOT_FOUND,
            Conflict(_) => StatusCode::CONFLICT,
            Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        };
        Self(status, e.to_string())
    }
}
