//! Platform-owned Kernel jobs.
use crate::Result;
use crate::scheduler::{
    application::TaskHandler,
    domain::{Claim, JobScope},
};
use serde_json::{Value, json};

pub struct Heartbeat;

#[async_trait::async_trait]
impl TaskHandler for Heartbeat {
    fn scope(&self) -> JobScope {
        JobScope::Platform
    }

    fn code(&self) -> &'static str {
        "system.heartbeat"
    }

    fn label(&self) -> &'static str {
        "系统心跳检查"
    }

    async fn execute(&self, c: &Claim) -> Result<Value> {
        Ok(json!({"message_key":"job.heartbeat.ok","run_id":c.run_id}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheduler::domain::JobOwner;

    fn claim() -> Claim {
        Claim {
            job_id: "123".into(),
            owner: JobOwner::Platform,
            handler: "system.heartbeat".into(),
            params: json!({}),
            run_id: "run-heartbeat-001".into(),
        }
    }

    // CSJ001
    #[test]
    fn heartbeat_descriptor_preserves_platform_scope() {
        assert_eq!(Heartbeat.scope(), JobScope::Platform);
        assert_eq!(Heartbeat.code(), "system.heartbeat");
        assert_eq!(Heartbeat.label(), "系统心跳检查");
    }

    // CSJ002
    #[tokio::test]
    async fn heartbeat_output_preserves_actual_claim_run_id() {
        let c = claim();
        let result = Heartbeat.execute(&c).await.unwrap();
        assert_eq!(
            result,
            json!({"message_key": "job.heartbeat.ok", "run_id": c.run_id})
        );
        assert_eq!(result.as_object().unwrap().len(), 2);
    }
}
