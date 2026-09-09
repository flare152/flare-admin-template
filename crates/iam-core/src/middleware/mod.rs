//! Axum / HTTP 侧常用的轻量中间件与请求头工具（可按需组合；不强制引入 Tower Layer）。
//!
//! ## 子模块
//!
//! | 子模块 | 内容 |
//! |--------|------|
//! [`bearer`] | `Authorization: Bearer` 解析 |
//! [`headers`] | 通用请求头读取（去空白、可选 / 必填） |
//! [`known`] | 常用自定义头名常量 |

pub mod bearer;
pub mod headers;
pub mod known;

pub use bearer::extract_bearer;
pub use headers::{required_trimmed_header, tenant_id_from_headers, trimmed_header};
