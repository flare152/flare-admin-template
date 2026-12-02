use super::*;
use crate::scheduler::domain::Input;
pub struct SaveJob {
    pub owner: JobOwner,
    pub id: Option<String>,
    pub input: Input,
}
pub struct CommandHandler<R> {
    pub repository: R,
    pub registry: Registry,
}
impl<R: JobRepository> CommandHandler<R> {
    pub async fn save(&self, c: SaveJob) -> Result<String> {
        let handler = self
            .registry
            .get(&c.input.handler)
            .ok_or_else(|| flare_admin_kernel::Error::bad("error.job.handler"))?;
        if handler.scope() != c.owner.scope() {
            return Err(flare_admin_kernel::Error::Forbidden);
        }
        self.repository
            .save(&c.owner, c.id, Job::new(c.input)?)
            .await
    }
    pub async fn delete(&self, t: &JobOwner, id: &str) -> Result<()> {
        self.repository.delete(t, id).await
    }
    pub async fn trigger(&self, t: &JobOwner, id: &str) -> Result<()> {
        self.repository.trigger(t, id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    struct Probe(Arc<AtomicBool>);
    #[async_trait::async_trait]
    impl JobRepository for Probe {
        async fn save(&self, _: &JobOwner, _: Option<String>, _: Job) -> Result<String> {
            self.0.store(true, Ordering::SeqCst);
            Ok("1".into())
        }
        async fn delete(&self, _: &JobOwner, _: &str) -> Result<()> {
            unreachable!()
        }
        async fn trigger(&self, _: &JobOwner, _: &str) -> Result<()> {
            unreachable!()
        }
    }
    #[tokio::test]
    async fn unknown_handler_never_reaches_repository() {
        let called = Arc::new(AtomicBool::new(false));
        let h = CommandHandler {
            repository: Probe(called.clone()),
            registry: Registry::default(),
        };
        let result = h
            .save(SaveJob {
                owner: JobOwner::Tenant(flare_admin_kernel::TenantId::new("1").unwrap()),
                id: None,
                input: Input {
                    name: "test".into(),
                    handler: "shell.exec".into(),
                    cron: "0 * * * * *".into(),
                    enabled: false,
                    params: serde_json::json!({}),
                },
            })
            .await;
        assert!(result.is_err());
        assert!(!called.load(Ordering::SeqCst));
    }

    struct Handler(JobScope);
    #[async_trait::async_trait]
    impl TaskHandler for Handler {
        fn code(&self) -> &'static str {
            match self.0 {
                JobScope::Platform => "platform",
                JobScope::Tenant => "tenant",
            }
        }
        fn label(&self) -> &'static str {
            self.code()
        }
        fn scope(&self) -> JobScope {
            self.0
        }
        async fn execute(&self, _: &Claim) -> Result<Value> {
            unreachable!()
        }
    }

    #[tokio::test]
    async fn saves_require_matching_handler_scope_and_descriptors_are_filtered() {
        let called = Arc::new(AtomicBool::new(false));
        let mut registry = Registry::default();
        registry.register(Handler(JobScope::Platform)).unwrap();
        registry.register(Handler(JobScope::Tenant)).unwrap();
        for (scope, code) in [
            (JobScope::Platform, "platform"),
            (JobScope::Tenant, "tenant"),
        ] {
            assert_eq!(
                registry.descriptors_for(scope),
                serde_json::json!([{"value":code,"label":code}])
            );
        }
        let h = CommandHandler {
            repository: Probe(called.clone()),
            registry,
        };
        for owner in [
            JobOwner::Platform,
            JobOwner::Tenant(flare_admin_kernel::TenantId::new("1").unwrap()),
        ] {
            for scope in [JobScope::Platform, JobScope::Tenant] {
                for id in [None, Some("existing".into())] {
                    called.store(false, Ordering::SeqCst);
                    let result = h
                        .save(SaveJob {
                            owner: owner.clone(),
                            id,
                            input: Input {
                                name: "test".into(),
                                handler: Handler(scope).code().into(),
                                cron: "0 * * * * *".into(),
                                enabled: true,
                                params: serde_json::json!({}),
                            },
                        })
                        .await;
                    if scope == owner.scope() {
                        assert!(result.is_ok());
                        assert!(called.load(Ordering::SeqCst));
                    } else {
                        assert!(matches!(result, Err(flare_admin_kernel::Error::Forbidden)));
                        assert!(!called.load(Ordering::SeqCst));
                    }
                }
            }
        }
    }
}
