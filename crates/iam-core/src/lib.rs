//! IAM 基础 crate：统一 HTTP 响应契约、JWT（签发 / 校验 / 过期窗口内续签）、**统一错误**、**密码学**、主体上下文、Axum 侧常用抽取。
//!
//! ## 模块
//!
//! | 模块 | 职责 |
//! |------|------|
//! [`contract`] | [`ApiResponse`]（对齐 flare-core-transport）、[`ApiErrorI18n`]、分页、健康检查 |
//! [`jwt`] | HS256 access token |
//! [`crypto`] | Argon2 密码哈希与校验（员工账号等可共用） |
//! [`error`] | [`IamCoreError`]、[`IamErrorCode`]、[`IamLocalizedError`]、[`IamErrorBuilder`]、[`IamResult`] |
//! [`context`] | 从 token 解析出的调用主体摘要 |
//! [`middleware`] | Bearer、通用请求头、[`middleware::tenant_id_from_headers`]（**仅运维/路由元数据，不作鉴权租户来源**）、常用头名常量 |
//! [`snowflake`] | 进程内雪花 ID（十进制字符串） |
//! [`time_ms`] | Unix 毫秒时间戳（`i64`，与 BIGINT 毫秒列一致） |
//! [`ids`] | 种子 ID 常量与纯数字串校验 |

pub mod context;
pub mod contract;
pub mod crypto;
pub mod error;
pub mod ids;
pub mod jwt;
pub mod middleware;
pub mod snowflake;
pub mod time_ms;

pub use context::IamSubject;
pub use contract::{
    ApiErrorI18n, ApiResponse, HealthCheckResponse, PagedResponse, PaginationQuery,
};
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
