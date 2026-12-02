//! Composition root: handlers communicate through other contexts' application APIs.
use flare_admin_kernel::Result;
use flare_admin_scheduler::{
    application::{Registry, TaskHandler},
    domain::Claim,
};
use serde_json::{Value, json};
struct Heartbeat;
#[async_trait::async_trait]
impl TaskHandler for Heartbeat {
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
struct DictionaryStatistics(flare_admin_dictionary::infrastructure::Postgres);
#[async_trait::async_trait]
impl TaskHandler for DictionaryStatistics {
    fn code(&self) -> &'static str {
        "dictionary.statistics"
    }
    fn label(&self) -> &'static str {
        "字典统计"
    }
    async fn execute(&self, c: &Claim) -> Result<Value> {
        let count = flare_admin_dictionary::application::queries::QueryHandler(self.0.clone())
            .count(&c.tenant)
            .await?;
        Ok(json!({"dictionary_count":count}))
    }
}
pub fn registry(pool: sqlx::PgPool) -> Result<Registry> {
    let mut r = Registry::default();
    r.register(Heartbeat)?;
    r.register(DictionaryStatistics(
        flare_admin_dictionary::infrastructure::Postgres { pool },
    ))?;
    Ok(r)
}
pub async fn run(s: crate::AppState, stop: tokio::sync::watch::Receiver<bool>) -> Result<()> {
    flare_admin_scheduler::application::worker::run(
        flare_admin_scheduler::infrastructure::Postgres { pool: s.pool },
        s.tasks,
        stop,
    )
    .await
}
