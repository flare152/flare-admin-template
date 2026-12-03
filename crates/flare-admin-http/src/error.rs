//! The response envelope (`{"code":200,"data":…}`) and the error every handler returns; the
//! localization layer turns an error's message key into the caller's language.
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use flare_admin_iam::api::{IamCoreError, IamErrorCode};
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
    pub fault: Option<flare_admin_kernel::api::fault::Fault>,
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
        Self::new(StatusCode::UNAUTHORIZED, "error.auth.expired")
    }
    pub fn forbidden() -> Self {
        Self::new(StatusCode::FORBIDDEN, "error.auth.forbidden")
    }
    pub fn missing() -> Self {
        Self::new(StatusCode::NOT_FOUND, "error.record.missing")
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
                return Self::new(StatusCode::CONFLICT, "error.record.duplicate");
            }
            if d.is_foreign_key_violation() {
                return Self::bad("error.record.referenced");
            }
        }
        tracing::error!(error = %e, "database operation failed");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "error.service.unavailable",
        )
    }
}
impl From<IamCoreError> for ApiError {
    fn from(e: IamCoreError) -> Self {
        Self::new(iam_status(&e), e.to_string())
    }
}
fn iam_status(e: &IamCoreError) -> StatusCode {
    match e {
        IamCoreError::Validation(_) => StatusCode::BAD_REQUEST,
        IamCoreError::Unauthorized => StatusCode::UNAUTHORIZED,
        IamCoreError::Cryptography(_) | IamCoreError::ExternalService(_) => {
            StatusCode::INTERNAL_SERVER_ERROR
        }
        IamCoreError::Localized(l) => match l.code {
            IamErrorCode::AuthenticationFailed
            | IamErrorCode::TokenInvalid
            | IamErrorCode::TokenExpired
            | IamErrorCode::AuthenticationExpired => StatusCode::UNAUTHORIZED,
            IamErrorCode::PermissionDenied => StatusCode::FORBIDDEN,
            IamErrorCode::InvalidParameter | IamErrorCode::BadRequest => StatusCode::BAD_REQUEST,
            IamErrorCode::ServiceUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            IamErrorCode::InternalError | IamErrorCode::DatabaseError => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        },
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

impl From<flare_admin_kernel::api::Error> for ApiError {
    fn from(e: flare_admin_kernel::api::Error) -> Self {
        use flare_admin_kernel::api::Error::*;
        if let Business(fault) = e {
            use flare_admin_kernel::api::fault::FaultKind;
            let status = match fault.kind {
                FaultKind::Authentication => StatusCode::UNAUTHORIZED,
                FaultKind::Validation => StatusCode::BAD_REQUEST,
                FaultKind::Conflict => StatusCode::CONFLICT,
                FaultKind::NotFound => StatusCode::NOT_FOUND,
                FaultKind::Forbidden => StatusCode::FORBIDDEN,
                FaultKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
                FaultKind::Timeout => StatusCode::GATEWAY_TIMEOUT,
                FaultKind::Unprocessable => StatusCode::UNPROCESSABLE_ENTITY,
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

impl From<flare_admin_kernel::api::fault::Fault> for ApiError {
    fn from(fault: flare_admin_kernel::api::fault::Fault) -> Self {
        flare_admin_kernel::api::Error::Business(fault).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_admin_kernel::api::fault::{Fault, FaultKind};

    /// Core admin-gateway failures arrive as faults; each kind keeps its own HTTP status
    /// (a Core timeout is 504, not the 503 of an outage).
    #[test]
    fn fault_kinds_keep_their_http_status() {
        for (kind, status) in [
            (FaultKind::Validation, StatusCode::BAD_REQUEST),
            (FaultKind::Forbidden, StatusCode::FORBIDDEN),
            (FaultKind::NotFound, StatusCode::NOT_FOUND),
            (FaultKind::Unavailable, StatusCode::SERVICE_UNAVAILABLE),
            (FaultKind::Timeout, StatusCode::GATEWAY_TIMEOUT),
            (FaultKind::Unprocessable, StatusCode::UNPROCESSABLE_ENTITY),
        ] {
            let error = ApiError::from(Fault::new(kind, "error.im.core.timeout"));
            assert_eq!(error.status, status, "{kind:?}");
            assert_eq!(error.message, "error.im.core.timeout");
        }
    }
}
