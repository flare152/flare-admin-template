//! 多服务共用的 HTTP 传输契约（与具体领域 crate 解耦）。

mod envelope;
mod health;
mod page;

pub use envelope::{ApiErrorI18n, ApiResponse};
pub use health::HealthCheckResponse;
pub use page::{PagedResponse, PaginationQuery};
