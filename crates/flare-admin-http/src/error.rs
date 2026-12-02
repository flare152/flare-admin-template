use axum::http::StatusCode;
use flare_admin_iam::{IamCoreError, IamErrorCode};
pub fn iam_status(e: &IamCoreError) -> StatusCode {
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
