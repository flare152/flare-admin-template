pub mod commands;
pub mod queries;
pub mod worker;
use crate::scheduler::domain::{Claim, Job, JobOwner, JobScope, Outcome};
use async_trait::async_trait;
use flare_admin_kernel::{Page, Result};
use serde_json::Value;
#[async_trait]
pub trait JobRepository: Send + Sync {
    async fn save(&self, t: &JobOwner, id: Option<String>, job: Job) -> Result<String>;
    async fn delete(&self, t: &JobOwner, id: &str) -> Result<()>;
    async fn trigger(&self, t: &JobOwner, id: &str) -> Result<()>;
}
#[async_trait]
pub trait JobReadModel: Send + Sync {
    async fn list(&self, t: &JobOwner, p: Page) -> Result<Value>;
    async fn detail(&self, t: &JobOwner, id: &str) -> Result<Value>;
    async fn runs(&self, t: &JobOwner, id: &str, p: Page) -> Result<Value>;
}
#[async_trait]
pub trait ExecutionRepository: Send + Sync {
    async fn claim(&self) -> Result<Option<Claim>>;
    async fn finish(&self, claim: &Claim, outcome: Outcome) -> Result<()>;
}
#[async_trait]
pub trait TaskHandler: Send + Sync {
    fn code(&self) -> &'static str;
    fn label(&self) -> &'static str;
    fn scope(&self) -> JobScope;
    async fn execute(&self, claim: &Claim) -> Result<Value>;
}
#[derive(Clone, Default)]
pub struct Registry(std::collections::BTreeMap<&'static str, std::sync::Arc<dyn TaskHandler>>);
impl Registry {
    pub fn register(&mut self, h: impl TaskHandler + 'static) -> Result<()> {
        if self.0.contains_key(h.code()) {
            return Err(flare_admin_kernel::Error::Conflict(
                "error.job.duplicate".into(),
            ));
        }
        self.0.insert(h.code(), std::sync::Arc::new(h));
        Ok(())
    }
    /// Every registered handler's code and scope.
    pub fn handlers(&self) -> impl Iterator<Item = (&'static str, JobScope)> + '_ {
        self.0.iter().map(|(code, h)| (*code, h.scope()))
    }
    pub fn get(&self, code: &str) -> Option<&std::sync::Arc<dyn TaskHandler>> {
        self.0.get(code)
    }
    pub fn descriptors_for(&self, scope: JobScope) -> Value {
        serde_json::json!(
            self.0
                .values()
                .filter(|h| h.scope() == scope)
                .map(|h| serde_json::json!({"value":h.code(),"label":h.label()}))
                .collect::<Vec<_>>()
        )
    }
}
