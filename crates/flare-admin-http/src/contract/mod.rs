//! 多服务共用的 HTTP 传输契约（与具体领域 crate 解耦）。

mod envelope;

pub use envelope::{ApiErrorI18n, ApiResponse};
