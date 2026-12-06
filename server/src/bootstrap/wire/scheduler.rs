//! Composition root: register context-owned handlers with explicit cross-context adapters.
use flare_admin_iam::api::RoleBundlePublish;
use flare_admin_kernel::api::{Result, scheduler::application::Registry};
use std::sync::Arc;

struct AuditedTask<H>(H);
#[async_trait::async_trait]
impl<H: flare_admin_kernel::api::scheduler::application::TaskHandler>
    flare_admin_kernel::api::scheduler::application::TaskHandler for AuditedTask<H>
{
    fn code(&self) -> &'static str {
        self.0.code()
    }
    fn label(&self) -> &'static str {
        self.0.label()
    }
    fn scope(&self) -> flare_admin_kernel::api::scheduler::domain::JobScope {
        self.0.scope()
    }
    async fn execute(
        &self,
        claim: &flare_admin_kernel::api::scheduler::domain::Claim,
    ) -> Result<serde_json::Value> {
        flare_admin_audit::api::jobs::scoped(claim.clone(), self.0.execute(claim)).await
    }
}
fn register(
    r: &mut Registry,
    h: impl flare_admin_kernel::api::scheduler::application::TaskHandler + 'static,
) -> Result<()> {
    r.register(AuditedTask(h))
}

/// Composition root of every scheduled job; each dependency is passed explicitly on purpose.
pub fn registry(
    pool: sqlx::PgPool,
    iam: flare_admin_iam::api::IamHost,
    iam_keys: Arc<flare_admin_iam::api::IamKeys>,
) -> Result<Registry> {
    registry_with_files(pool, iam, iam_keys, &Default::default())
}

pub fn registry_with_files(
    pool: sqlx::PgPool,
    iam: flare_admin_iam::api::IamHost,
    iam_keys: Arc<flare_admin_iam::api::IamKeys>,
    files: &flare_admin_files::api::BytesStore,
) -> Result<Registry> {
    let mut r = Registry::default();
    match files {
        #[cfg(feature = "files-s3")]
        flare_admin_files::api::BytesStore::S3(store) => register(
            &mut r,
            flare_admin_files::api::Cleanup {
                pool: pool.clone(),
                store: store.clone(),
            },
        )?,
        flare_admin_files::api::BytesStore::Postgres => {}
    }
    let publisher = Arc::new(crate::bootstrap::wire::iam::RoleBundlePublisher {
        pool: pool.clone(),
        host: iam,
        keys: iam_keys,
    });
    register(
        &mut r,
        flare_admin_iam::api::IamRetention(Arc::new(crate::bootstrap::wire::iam::Retention(pool))),
    )?;
    register(&mut r, RoleBundlePublish(publisher))?;
    register(&mut r, flare_admin_kernel::api::jobs::Heartbeat)?;
    Ok(r)
}

pub async fn run(s: crate::AppState, stop: tokio::sync::watch::Receiver<bool>) -> Result<()> {
    flare_admin_kernel::api::scheduler::application::worker::run(
        crate::bootstrap::wire::kernel::job_repository(s.pool),
        s.tasks,
        stop,
    )
    .await
}

#[cfg(test)]
mod audit_scope_tests {
    use super::*;
    use flare_admin_kernel::api::scheduler::{
        application::TaskHandler,
        domain::{Claim, JobOwner, JobScope},
    };
    struct Probe;
    #[async_trait::async_trait]
    impl TaskHandler for Probe {
        fn code(&self) -> &'static str {
            "probe"
        }
        fn label(&self) -> &'static str {
            "probe"
        }
        fn scope(&self) -> JobScope {
            JobScope::Platform
        }
        async fn execute(&self, c: &Claim) -> Result<serde_json::Value> {
            assert_eq!(
                flare_admin_audit::api::jobs::current().unwrap().run_id,
                c.run_id
            );
            assert!(
                tokio::spawn(async { flare_admin_audit::api::jobs::current().is_none() })
                    .await
                    .unwrap()
            );
            Ok(serde_json::json!({}))
        }
    }
    #[tokio::test]
    async fn registered_task_installs_and_clears_real_run_scope() {
        let mut r = Registry::default();
        register(&mut r, Probe).unwrap();
        r.get("probe")
            .unwrap()
            .execute(&Claim {
                job_id: "1".into(),
                owner: JobOwner::Platform,
                handler: "probe".into(),
                params: serde_json::json!({}),
                run_id: "owned-run".into(),
            })
            .await
            .unwrap();
        assert!(flare_admin_audit::api::jobs::current().is_none());
    }
}
