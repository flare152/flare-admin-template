use chrono::Utc;
use cron::Schedule;
use flare_admin_kernel::{Error, Result, TenantId, required};
use serde::Deserialize;
use serde_json::{Value, json};
use std::str::FromStr;
/// Handler authority is declared in code, never chosen in the request payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobScope {
    Platform,
    Tenant,
}
/// Scheduler-local ownership. `*` must not become a valid business TenantId.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobOwner {
    Platform,
    Tenant(TenantId),
}
impl JobOwner {
    pub fn scope(&self) -> JobScope {
        match self {
            Self::Platform => JobScope::Platform,
            Self::Tenant(_) => JobScope::Tenant,
        }
    }
    pub fn as_str(&self) -> &str {
        match self {
            Self::Platform => "*",
            Self::Tenant(tenant) => tenant.as_str(),
        }
    }
    pub fn tenant(&self) -> Result<&TenantId> {
        match self {
            Self::Tenant(tenant) => Ok(tenant),
            Self::Platform => Err(Error::Forbidden),
        }
    }
    pub(crate) fn from_stored(value: &str) -> Result<Self> {
        if value == "*" {
            Ok(Self::Platform)
        } else {
            TenantId::new(value).map(Self::Tenant)
        }
    }
}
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
    let schedule = Schedule::from_str(expression).map_err(|_| Error::bad("error.job.cron"))?;
    schedule
        .upcoming(Utc)
        .next()
        .map(|t| t.timestamp_millis())
        .ok_or_else(|| Error::bad("error.job.future"))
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
            return Err(Error::bad("error.job.params"));
        }
        let next_run_at = next_run(&input.cron)?;
        Ok(Self { input, next_run_at })
    }
}
#[derive(Clone)]
pub struct Claim {
    pub job_id: String,
    pub owner: JobOwner,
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
    fn platform_owner_is_not_a_tenant() {
        let platform = JobOwner::from_stored("*").unwrap();
        assert_eq!(platform.scope(), JobScope::Platform);
        assert!(platform.tenant().is_err());
        assert!(TenantId::new("*").is_err());
        assert_eq!(
            JobOwner::from_stored("123")
                .unwrap()
                .tenant()
                .unwrap()
                .as_str(),
            "123"
        );
        for invalid in ["", "../1", " *", "0 OR 1=1"] {
            assert!(JobOwner::from_stored(invalid).is_err());
        }
    }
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
