//! IAM 基础层错误处理（结构对齐 flare-core-base `error` 模块）。
//!
//! 参考实现路径：`flare-server-core/flare-core-base/src/error`（`code` / `localized` / `builder` + 统一枚举）。
//!
//! 保留 [`IamCoreError::Validation`] 等简写变体，避免既有调用点一次性重写。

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

impl From<flare_admin_kernel::PasswordError> for IamCoreError {
    fn from(e: flare_admin_kernel::PasswordError) -> Self {
        match e {
            flare_admin_kernel::PasswordError::Validation(m) => Self::Validation(m),
            flare_admin_kernel::PasswordError::Cryptography(m) => Self::Cryptography(m),
        }
    }
}
