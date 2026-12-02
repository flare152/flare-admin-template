pub mod commands;
pub mod queries;
pub mod worker;
use crate::domain::{Claim, Job, Outcome};
use async_trait::async_trait;
use flare_admin_kernel::{Page, Result, TenantId};
use serde_json::Value;
#[async_trait]
pub trait JobRepository: Send + Sync {
    async fn save(&self, t: &TenantId, id: Option<String>, job: Job) -> Result<String>;
    async fn delete(&self, t: &TenantId, id: &str) -> Result<()>;
    async fn trigger(&self, t: &TenantId, id: &str) -> Result<()>;
}
#[async_trait]
pub trait JobReadModel: Send + Sync {
    async fn list(&self, t: &TenantId, p: Page) -> Result<Value>;
    async fn detail(&self, t: &TenantId, id: &str) -> Result<Value>;
    async fn runs(&self, t: &TenantId, id: &str, p: Page) -> Result<Value>;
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
    async fn execute(&self, claim: &Claim) -> Result<Value>;
}
#[derive(Clone, Default)]
pub struct Registry(std::collections::BTreeMap<&'static str, std::sync::Arc<dyn TaskHandler>>);
impl Registry {
    pub fn register(&mut self, h: impl TaskHandler + 'static) -> Result<()> {
        if self.0.contains_key(h.code()) {
            return Err(flare_admin_kernel::Error::Conflict("处理器重复注册".into()));
        }
        self.0.insert(h.code(), std::sync::Arc::new(h));
        Ok(())
    }
    pub fn get(&self, code: &str) -> Option<&std::sync::Arc<dyn TaskHandler>> {
        self.0.get(code)
    }
    pub fn descriptors(&self) -> Value {
        serde_json::json!(
            self.0
                .values()
                .map(|h| serde_json::json!({"value":h.code(),"label":h.label()}))
                .collect::<Vec<_>>()
        )
    }
}
