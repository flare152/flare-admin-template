//! IAM 基础层错误处理（结构对齐 flare-core-base `error` 模块）。
//!
//! 参考实现路径：`flare-server-core/flare-core-base/src/error`（`code` / `localized` / `builder` + 统一枚举）。
//!
//! 本 crate 在 flare 风格之上保留 [`IamCoreError::Validation`] 等简写变体，避免 `iam-rbac-*` 大量调用点一次性重写。

mod builder;
mod code;
mod iam_error;
mod localized;

pub use builder::IamErrorBuilder;
pub use code::{IamErrorCategory, IamErrorCode};
pub use iam_error::IamCoreError;
pub use localized::IamLocalizedError;

/// 与 flare `error::Result<T>` 命名风格一致的别名。
pub type IamResult<T> = core::result::Result<T, IamCoreError>;

impl IamErrorBuilder {
    /// 构建带稳定错误码的 [`IamCoreError::Localized`]（对应 flare `ErrorBuilder::build_error`）。
    pub fn build_error(self) -> IamCoreError {
        IamCoreError::Localized(self.build())
    }
}
