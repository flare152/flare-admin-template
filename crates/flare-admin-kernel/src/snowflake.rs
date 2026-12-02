//! 64 位雪花 ID（时间戳 + 数据中心 + 机器 + 序列），输出为**纯十进制**字符串。

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;

/// 与生成器 epoch 对齐：2024-01-01 00:00:00 UTC（毫秒）。
pub const DEFAULT_SNOWFLAKE_EPOCH_MS: i64 = 1_704_067_200_000;

const SEQUENCE_MASK: i64 = (1 << 12) - 1;
const WORKER_MASK: i64 = (1 << 5) - 1;
const DATACENTER_MASK: i64 = (1 << 5) - 1;

#[derive(Debug, Error)]
pub enum SnowflakeError {
    #[error("clock moved backwards; rejected id generation")]
    ClockMovedBackwards,
}

/// 线程安全可复用；多进程部署须为每个进程配置不同的 `worker_id` / `datacenter_id`。
#[derive(Debug)]
pub struct SnowflakeGenerator {
    epoch_ms: i64,
    datacenter_id: i64,
    worker_id: i64,
    sequence: i64,
    last_ts: i64,
}

impl SnowflakeGenerator {
    #[must_use]
    pub fn new(epoch_ms: i64, datacenter_id: i64, worker_id: i64) -> Self {
        Self {
            epoch_ms,
            datacenter_id: datacenter_id & DATACENTER_MASK,
            worker_id: worker_id & WORKER_MASK,
            sequence: 0,
            last_ts: -1,
        }
    }

    /// 自增序列号；同一毫秒内冲突时自旋等到下一毫秒。
    pub fn next_id(&mut self) -> Result<i64, SnowflakeError> {
        let mut ts = current_millis_since_epoch(self.epoch_ms)?;

        if ts < self.last_ts {
            return Err(SnowflakeError::ClockMovedBackwards);
        }

        if ts == self.last_ts {
            self.sequence = (self.sequence + 1) & SEQUENCE_MASK;
            if self.sequence == 0 {
                ts = wait_next_millis(self.epoch_ms, ts)?;
            }
        } else {
            self.sequence = 0;
        }

        self.last_ts = ts;
        Ok((ts << 22) | (self.datacenter_id << 17) | (self.worker_id << 12) | self.sequence)
    }

    pub fn next_id_string(&mut self) -> Result<String, SnowflakeError> {
        self.next_id().map(|n| n.to_string())
    }
}

fn current_millis_since_epoch(epoch_ms: i64) -> Result<i64, SnowflakeError> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| SnowflakeError::ClockMovedBackwards)?;
    let ms = now.as_millis().min(i64::MAX as u128) as i64;
    let rel = ms.saturating_sub(epoch_ms);
    if rel < 0 {
        return Err(SnowflakeError::ClockMovedBackwards);
    }
    Ok(rel)
}

fn wait_next_millis(epoch_ms: i64, last: i64) -> Result<i64, SnowflakeError> {
    loop {
        let ts = current_millis_since_epoch(epoch_ms)?;
        if ts > last {
            return Ok(ts);
        }
        std::hint::spin_loop();
    }
}

pub trait IdSource: Send + Sync {
    fn is_retired(&self) -> bool;
    fn next_id_string(&self) -> flare_admin_kernel::Result<String>;
}
static SERVER_IDS: std::sync::Mutex<Option<Arc<dyn IdSource>>> = std::sync::Mutex::new(None);
pub fn install_source(source: Arc<dyn IdSource>) -> flare_admin_kernel::Result<()> {
    let mut current = SERVER_IDS
        .lock()
        .map_err(|_| flare_admin_kernel::Error::Unavailable)?;
    if current.as_ref().is_some_and(|v| !v.is_retired()) {
        return Err(flare_admin_kernel::Error::Unavailable);
    }
    *current = Some(source);
    Ok(())
}
/// Canonical staff/resource IDs have no environment/default worker fallback.
pub fn global_next_id_string() -> flare_admin_kernel::Result<String> {
    let current = SERVER_IDS
        .lock()
        .map_err(|_| flare_admin_kernel::Error::Unavailable)?
        .clone();
    #[cfg(test)]
    if current.is_none() {
        static TEST_IDS: std::sync::Mutex<SnowflakeGenerator> =
            std::sync::Mutex::new(SnowflakeGenerator {
                epoch_ms: DEFAULT_SNOWFLAKE_EPOCH_MS,
                datacenter_id: 16,
                worker_id: 0,
                sequence: 0,
                last_ts: -1,
            });
        return TEST_IDS
            .lock()
            .map_err(|_| flare_admin_kernel::Error::Unavailable)?
            .next_id_string()
            .map_err(|_| flare_admin_kernel::Error::Unavailable);
    }
    current
        .ok_or(flare_admin_kernel::Error::Unavailable)?
        .next_id_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monotonic_same_process() {
        let mut g = SnowflakeGenerator::new(DEFAULT_SNOWFLAKE_EPOCH_MS, 1, 2);
        let a = g.next_id().unwrap();
        let b = g.next_id().unwrap();
        assert!(b > a);
        let sa = g.next_id_string().unwrap();
        assert!(sa.chars().all(|c| c.is_ascii_digit()));
    }
}
