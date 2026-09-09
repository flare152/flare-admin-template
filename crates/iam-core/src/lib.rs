//! Framework-independent IAM identity, errors, cryptography and IDs.
pub mod context;
pub mod crypto;
pub mod error;
pub mod ids;
pub mod jwt;
pub mod snowflake;
pub mod time_ms;

pub use context::IamSubject;
pub use crypto::{hash_password, verify_password};
pub use error::{
    IamCoreError, IamErrorBuilder, IamErrorCategory, IamErrorCode, IamLocalizedError, IamResult,
};
pub use ids::{
    SEED_EMPLOYEE_ADMIN_ID, SEED_EMPLOYEE_SUPER_ADMIN_ID, SEED_TENANT_DEFAULT_ID,
    is_decimal_id_string,
};
pub use jwt::{AccessTokenClaims, Hs256AccessJwt, JwtError};
pub use snowflake::{
    DEFAULT_SNOWFLAKE_EPOCH_MS, SnowflakeError, SnowflakeGenerator, global_next_id_string,
};
pub use time_ms::unix_millis_now;
