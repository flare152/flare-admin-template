//! 纯数字字符串 ID 校验与全量迁移 / 种子数据对齐的常量（与 SQL INSERT 一致）。

/// 默认租户 `code = default` 的主键（与全量迁移、`SnowflakeId` u64 可容纳范围一致）。
pub const SEED_TENANT_DEFAULT_ID: &str = "1000000000000000001";
/// 预置租户管理员（`username = admin`）
pub const SEED_EMPLOYEE_ADMIN_ID: &str = "1000000000000000002";
/// 预置全局超级管理员（`username = superAdmin`）
pub const SEED_EMPLOYEE_SUPER_ADMIN_ID: &str = "1000000000000000003";

/// 业务/API 层的十进制 ID：**非空**且仅 ASCII 数字（雪花 ID 的字符串形式）。
#[inline]
pub fn is_decimal_id_string(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}
