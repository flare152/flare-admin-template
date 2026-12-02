//! Unix 毫秒时间戳（`i64`），与库内 `BIGINT` 毫秒列一致。

use std::time::{SystemTime, UNIX_EPOCH};

/// 当前 UTC 的 Unix 毫秒；早于 1970 时饱和为 0。
pub fn unix_millis_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}
