use super::*;
use crate::domain::Input;
pub struct SaveJob {
    pub tenant: TenantId,
    pub id: Option<String>,
    pub input: Input,
}
pub struct CommandHandler<R> {
    pub repository: R,
    pub registry: Registry,
}
impl<R: JobRepository> CommandHandler<R> {
    pub async fn save(&self, c: SaveJob) -> Result<String> {
        if self.registry.get(&c.input.handler).is_none() {
            return Err(flare_admin_kernel::Error::bad("请选择已注册的任务处理器"));
        }
        self.repository
            .save(&c.tenant, c.id, Job::new(c.input)?)
            .await
    }
    pub async fn delete(&self, t: &TenantId, id: &str) -> Result<()> {
        self.repository.delete(t, id).await
    }
    pub async fn trigger(&self, t: &TenantId, id: &str) -> Result<()> {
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
        async fn save(&self, _: &TenantId, _: Option<String>, _: Job) -> Result<String> {
            self.0.store(true, Ordering::SeqCst);
            Ok("1".into())
        }
        async fn delete(&self, _: &TenantId, _: &str) -> Result<()> {
            unreachable!()
        }
        async fn trigger(&self, _: &TenantId, _: &str) -> Result<()> {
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
                tenant: TenantId::new("1").unwrap(),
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
}
