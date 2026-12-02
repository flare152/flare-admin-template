use super::*;
use std::{sync::Arc, time::Duration};
pub async fn tick<R: ExecutionRepository>(repository: &R, registry: &Registry) -> Result<bool> {
    let Some(claim) = repository.claim().await? else {
        return Ok(false);
    };
    let outcome = if let Some(handler) = registry.get(&claim.handler)
        && handler.scope() == claim.owner.scope()
    {
        match tokio::time::timeout(Duration::from_secs(30), handler.execute(&claim)).await {
            Ok(Ok(v)) => Outcome::Success(v),
            Ok(Err(e)) => {
                tracing::warn!(error=%e,run_id=%claim.run_id,"job failed");
                Outcome::Failed
            }
            Err(_) => Outcome::TimedOut,
        }
    } else {
        Outcome::Failed
    };
    repository.finish(&claim, outcome).await?;
    Ok(true)
}
pub async fn run<R: ExecutionRepository + 'static>(
    repository: R,
    registry: Registry,
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    run_with_limits(repository, registry, stop, 4, Duration::from_secs(1)).await
}

async fn run_with_limits<R: ExecutionRepository + 'static>(
    repository: R,
    registry: Registry,
    mut stop: tokio::sync::watch::Receiver<bool>,
    max_in_flight: usize,
    period: Duration,
) -> Result<()> {
    let mut interval = tokio::time::interval(period);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let repository = Arc::new(repository);
    let registry = Arc::new(registry);
    let mut tasks = tokio::task::JoinSet::new();
    let mut task_failed = false;
    while !*stop.borrow() {
        tokio::select! {
            biased;
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() { break; }
            }
            completed = tasks.join_next(), if !tasks.is_empty() => {
                match completed.expect("nonempty task set") {
                    // Keep draining due work without adding one poll period per job.
                    Ok(Ok(true)) if !*stop.borrow() => spawn_tick(&mut tasks, &repository, &registry),
                    Ok(Ok(_)) => {},
                    Ok(Err(error)) => tracing::error!(%error, "scheduler tick failed"),
                    Err(_) => {
                        tracing::error!("scheduler task terminated unexpectedly");
                        task_failed = true;
                        break;
                    }
                }
            }
            _ = interval.tick() => {
                for _ in tasks.len()..max_in_flight {
                    spawn_tick(&mut tasks, &repository, &registry);
                }
            }
        }
    }
    // A claimed task may already have external effects. Drain it through finish
    // instead of aborting it on shutdown (or aborting siblings after a panic).
    while let Some(completed) = tasks.join_next().await {
        match completed {
            Ok(Err(error)) => tracing::error!(%error, "scheduler tick failed during shutdown"),
            Err(_) => {
                tracing::error!("scheduler task terminated unexpectedly during shutdown");
                task_failed = true;
            }
            _ => {}
        }
    }
    if task_failed {
        Err(flare_admin_kernel::Error::Unavailable)
    } else {
        Ok(())
    }
}

fn spawn_tick<R: ExecutionRepository + 'static>(
    tasks: &mut tokio::task::JoinSet<Result<bool>>,
    repository: &Arc<R>,
    registry: &Arc<Registry>,
) {
    let repository = repository.clone();
    let registry = registry.clone();
    tasks.spawn(async move { tick(repository.as_ref(), registry.as_ref()).await });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    struct Repo {
        claim: Claim,
        succeeded: Mutex<Option<bool>>,
    }
    #[async_trait::async_trait]
    impl ExecutionRepository for Repo {
        async fn claim(&self) -> Result<Option<Claim>> {
            Ok(Some(self.claim.clone()))
        }
        async fn finish(&self, _: &Claim, outcome: Outcome) -> Result<()> {
            *self.succeeded.lock().unwrap() = Some(matches!(outcome, Outcome::Success(_)));
            Ok(())
        }
    }
    struct Handler {
        scope: JobScope,
        executed: Arc<AtomicBool>,
    }
    #[async_trait::async_trait]
    impl TaskHandler for Handler {
        fn code(&self) -> &'static str {
            "test"
        }
        fn label(&self) -> &'static str {
            "test"
        }
        fn scope(&self) -> JobScope {
            self.scope
        }
        async fn execute(&self, _: &Claim) -> Result<Value> {
            self.executed.store(true, Ordering::SeqCst);
            Ok(serde_json::json!({}))
        }
    }
    #[tokio::test]
    async fn worker_rejects_mismatched_scope_even_if_storage_was_bypassed() {
        for owner in [
            JobOwner::Platform,
            JobOwner::Tenant(flare_admin_kernel::TenantId::new("1").unwrap()),
        ] {
            for scope in [JobScope::Platform, JobScope::Tenant] {
                let executed = Arc::new(AtomicBool::new(false));
                let mut registry = Registry::default();
                registry
                    .register(Handler {
                        scope,
                        executed: executed.clone(),
                    })
                    .unwrap();
                let repo = Repo {
                    claim: Claim {
                        job_id: "1".into(),
                        owner: owner.clone(),
                        handler: "test".into(),
                        params: serde_json::json!({}),
                        run_id: "run".into(),
                    },
                    succeeded: Mutex::new(None),
                };
                assert!(tick(&repo, &registry).await.unwrap());
                assert_eq!(executed.load(Ordering::SeqCst), scope == owner.scope());
                assert_eq!(
                    *repo.succeeded.lock().unwrap(),
                    Some(scope == owner.scope())
                );
            }
        }
    }

    #[derive(Clone, Default)]
    struct QueueRepo {
        pending: Arc<Mutex<VecDeque<Claim>>>,
        finished: Arc<Mutex<Vec<String>>>,
    }
    impl QueueRepo {
        fn push(&self, handler: &str, id: &str) {
            self.pending.lock().unwrap().push_back(Claim {
                job_id: id.into(),
                owner: JobOwner::Platform,
                handler: handler.into(),
                params: serde_json::json!({}),
                run_id: id.into(),
            });
        }
    }
    #[async_trait::async_trait]
    impl ExecutionRepository for QueueRepo {
        async fn claim(&self) -> Result<Option<Claim>> {
            Ok(self.pending.lock().unwrap().pop_front())
        }
        async fn finish(&self, claim: &Claim, outcome: Outcome) -> Result<()> {
            assert!(matches!(outcome, Outcome::Success(_)));
            self.finished.lock().unwrap().push(claim.run_id.clone());
            Ok(())
        }
    }

    struct ControlledHandler {
        code: &'static str,
        started: tokio::sync::mpsc::UnboundedSender<String>,
        gate: Option<Arc<tokio::sync::Semaphore>>,
    }
    #[async_trait::async_trait]
    impl TaskHandler for ControlledHandler {
        fn code(&self) -> &'static str {
            self.code
        }
        fn label(&self) -> &'static str {
            self.code
        }
        fn scope(&self) -> JobScope {
            JobScope::Platform
        }
        async fn execute(&self, claim: &Claim) -> Result<Value> {
            self.started.send(claim.run_id.clone()).unwrap();
            if let Some(gate) = &self.gate {
                gate.acquire().await.unwrap().forget();
            }
            Ok(serde_json::json!({}))
        }
    }

    #[tokio::test]
    async fn slow_job_does_not_block_unrelated_work() {
        let repo = QueueRepo::default();
        repo.push("slow", "slow");
        repo.push("fast", "fast");
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        let (started, mut events) = tokio::sync::mpsc::unbounded_channel();
        let mut registry = Registry::default();
        for (code, gate) in [("slow", Some(gate.clone())), ("fast", None)] {
            registry
                .register(ControlledHandler {
                    code,
                    started: started.clone(),
                    gate,
                })
                .unwrap();
        }
        let (stop, stopped) = tokio::sync::watch::channel(false);
        let worker = tokio::spawn(run_with_limits(
            repo.clone(),
            registry,
            stopped,
            2,
            Duration::from_millis(10),
        ));
        let mut observed = Vec::new();
        let both_started = tokio::time::timeout(Duration::from_secs(1), async {
            for _ in 0..2 {
                observed.push(events.recv().await.unwrap());
            }
        })
        .await;
        stop.send(true).unwrap();
        gate.add_permits(1);
        worker.await.unwrap().unwrap();
        assert!(
            both_started.is_ok(),
            "unrelated work waited for the blocked handler"
        );
        observed.sort();
        assert_eq!(observed, ["fast", "slow"]);
        assert_eq!(repo.finished.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn concurrency_is_bounded_and_stop_drains_claimed_work() {
        let repo = QueueRepo::default();
        for id in ["one", "two", "three"] {
            repo.push("blocked", id);
        }
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        let (started, mut events) = tokio::sync::mpsc::unbounded_channel();
        let mut registry = Registry::default();
        registry
            .register(ControlledHandler {
                code: "blocked",
                started,
                gate: Some(gate.clone()),
            })
            .unwrap();
        let (stop, stopped) = tokio::sync::watch::channel(false);
        let worker = tokio::spawn(run_with_limits(
            repo.clone(),
            registry,
            stopped,
            2,
            Duration::from_millis(10),
        ));
        let two_started = tokio::time::timeout(Duration::from_secs(1), async {
            for _ in 0..2 {
                events.recv().await.unwrap();
            }
        })
        .await;
        let third_started = if two_started.is_ok() {
            tokio::time::timeout(Duration::from_millis(40), events.recv())
                .await
                .is_ok()
        } else {
            false
        };
        stop.send(true).unwrap();
        assert!(!worker.is_finished(), "stop discarded in-flight work");
        gate.add_permits(3);
        worker.await.unwrap().unwrap();
        assert!(
            two_started.is_ok(),
            "worker did not fill its bounded capacity"
        );
        assert!(!third_started, "worker exceeded its concurrency bound");
        assert_eq!(repo.finished.lock().unwrap().len(), 2);
        assert_eq!(
            repo.pending.lock().unwrap().len(),
            1,
            "stop admitted another claim"
        );
    }

    #[tokio::test]
    async fn due_backlog_drains_without_waiting_one_poll_per_job() {
        let repo = QueueRepo::default();
        for id in 0..10 {
            repo.push("fast", &id.to_string());
        }
        let (started, mut events) = tokio::sync::mpsc::unbounded_channel();
        let mut registry = Registry::default();
        registry
            .register(ControlledHandler {
                code: "fast",
                started,
                gate: None,
            })
            .unwrap();
        let (stop, stopped) = tokio::sync::watch::channel(false);
        let worker = tokio::spawn(run_with_limits(
            repo.clone(),
            registry,
            stopped,
            2,
            Duration::from_secs(60),
        ));
        let all_started = tokio::time::timeout(Duration::from_secs(1), async {
            for _ in 0..10 {
                events.recv().await.unwrap();
            }
        })
        .await;
        stop.send(true).unwrap();
        worker.await.unwrap().unwrap();
        assert!(all_started.is_ok(), "due work waited for another poll");
        assert_eq!(repo.finished.lock().unwrap().len(), 10);
    }

    #[tokio::test]
    async fn already_stopped_worker_does_not_claim() {
        let repo = QueueRepo::default();
        repo.push("unused", "pending");
        let (_stop, stopped) = tokio::sync::watch::channel(true);
        run(repo.clone(), Registry::default(), stopped)
            .await
            .unwrap();
        assert_eq!(repo.pending.lock().unwrap().len(), 1);
        assert!(repo.finished.lock().unwrap().is_empty());
    }
}
