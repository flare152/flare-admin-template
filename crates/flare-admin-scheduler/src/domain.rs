use chrono::Utc;
use cron::Schedule;
use flare_admin_kernel::{Error, Result, required};
use serde::Deserialize;
use serde_json::{Value, json};
use std::str::FromStr;
#[derive(Deserialize)]
pub struct Input {
    pub name: String,
    pub handler: String,
    pub cron: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "empty")]
    pub params: Value,
}
fn empty() -> Value {
    json!({})
}
pub fn next_run(expression: &str) -> Result<i64> {
    let schedule = Schedule::from_str(expression)
        .map_err(|_| Error::bad("Cron 使用 6 或 7 段格式：秒 分 时 日 月 星期 [年]，时区 UTC"))?;
    schedule
        .upcoming(Utc)
        .next()
        .map(|t| t.timestamp_millis())
        .ok_or_else(|| Error::bad("Cron 没有未来执行时间"))
}
pub struct Job {
    pub(crate) input: Input,
    pub(crate) next_run_at: i64,
}
impl Job {
    pub fn new(input: Input) -> Result<Self> {
        required(&input.name, "任务名称", 128)?;
        required(&input.handler, "处理器", 128)?;
        if !input.params.is_object() || input.params.to_string().len() > 8192 {
            return Err(Error::bad("任务参数必须是 8KB 以内的 JSON 对象"));
        }
        let next_run_at = next_run(&input.cron)?;
        Ok(Self { input, next_run_at })
    }
}
#[derive(Clone)]
pub struct Claim {
    pub job_id: String,
    pub tenant: flare_admin_kernel::TenantId,
    pub handler: String,
    pub params: Value,
    pub run_id: String,
}
pub enum Outcome {
    Success(Value),
    Failed,
    TimedOut,
}
impl Outcome {
    pub fn persisted(self) -> (&'static str, Value) {
        match self {
            Self::Success(v) => ("success", v),
            Self::Failed => (
                "failed",
                json!({"error":"任务执行失败，请根据运行 ID 查询服务日志"}),
            ),
            Self::TimedOut => ("timed_out", json!({"error":"任务超过 30 秒执行上限"})),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_cron() {
        assert!(next_run("0 */5 * * * *").unwrap() > Utc::now().timestamp_millis());
        assert!(next_run("not-a-cron").is_err());
    }
    #[test]
    fn rejects_nonobject_params() {
        assert!(
            Job::new(Input {
                name: "job".into(),
                handler: "test".into(),
                cron: "0 * * * * *".into(),
                enabled: false,
                params: json!([])
            })
            .is_err()
        );
    }
}
