//! IAM-owned jobs: role bundle publication and retention.
use flare_admin_kernel::Result;
use flare_admin_kernel::scheduler::{
    application::TaskHandler,
    domain::{Claim, JobScope},
};
use serde_json::Value;
use std::sync::Arc;

use crate::domain::ports::{RetentionPort, RoleBundlePublisher};

pub struct RoleBundlePublish(pub Arc<dyn RoleBundlePublisher>);

#[async_trait::async_trait]
impl TaskHandler for RoleBundlePublish {
    fn scope(&self) -> JobScope {
        JobScope::Platform
    }

    fn code(&self) -> &'static str {
        "role_bundle_publish"
    }

    fn label(&self) -> &'static str {
        "角色权限包发布"
    }

    async fn execute(&self, _c: &Claim) -> Result<Value> {
        self.0.publish(false).await
    }
}

/// Prunes expired staff sessions, login throttle windows and consumed role-change events.
pub struct IamRetention(pub Arc<dyn RetentionPort>);

#[async_trait::async_trait]
impl TaskHandler for IamRetention {
    fn scope(&self) -> JobScope {
        JobScope::Platform
    }

    fn code(&self) -> &'static str {
        "iam_retention"
    }

    fn label(&self) -> &'static str {
        "员工会话与登录记录清理"
    }

    async fn execute(&self, _c: &Claim) -> Result<Value> {
        self.0.prune().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_admin_kernel::Error;
    use flare_admin_kernel::scheduler::domain::JobOwner;
    use serde_json::json;
    use std::sync::Mutex;

    struct RecordingPublisher {
        forces: Mutex<Vec<bool>>,
        result: Mutex<Option<Result<Value>>>,
    }

    impl RecordingPublisher {
        fn new(result: Result<Value>) -> Self {
            Self {
                forces: Mutex::new(Vec::new()),
                result: Mutex::new(Some(result)),
            }
        }
    }

    #[async_trait::async_trait]
    impl RoleBundlePublisher for RecordingPublisher {
        async fn publish(&self, force: bool) -> Result<Value> {
            self.forces.lock().unwrap().push(force);
            self.result
                .lock()
                .unwrap()
                .take()
                .expect("the handler must invoke publish exactly once")
        }
    }

    fn claim() -> Claim {
        Claim {
            job_id: "123".into(),
            owner: JobOwner::Platform,
            handler: "role_bundle_publish".into(),
            params: json!({"force": true}),
            run_id: "run-role-bundle-001".into(),
        }
    }

    // CSJ007
    #[tokio::test]
    async fn normal_role_bundle_publish_is_false_and_returns_unmodified_report() {
        let report = json!({"status": "published", "version": 123, "test_only": [1, 2]});
        let publisher = Arc::new(RecordingPublisher::new(Ok(report.clone())));
        let job = RoleBundlePublish(publisher.clone());
        assert_eq!(job.scope(), JobScope::Platform);
        assert_eq!(job.code(), "role_bundle_publish");
        assert_eq!(job.label(), "角色权限包发布");
        assert_eq!(job.execute(&claim()).await.unwrap(), report);
        assert_eq!(*publisher.forces.lock().unwrap(), vec![false]);
    }

    // CSJ008
    #[tokio::test]
    async fn role_bundle_publish_forwards_publisher_failure() {
        for error in [
            Error::Unavailable,
            Error::Conflict("publisher sentinel".into()),
        ] {
            let is_conflict = matches!(&error, Error::Conflict(_));
            let publisher = Arc::new(RecordingPublisher::new(Err(error)));
            let job = RoleBundlePublish(publisher.clone());
            let result = job.execute(&claim()).await;
            match result {
                Err(Error::Conflict(message)) if is_conflict => {
                    assert_eq!(message, "publisher sentinel");
                }
                Err(Error::Unavailable) if !is_conflict => {}
                other => panic!("publisher failure must propagate unchanged, got {other:?}"),
            }
            assert_eq!(*publisher.forces.lock().unwrap(), vec![false]);
        }
    }
}
