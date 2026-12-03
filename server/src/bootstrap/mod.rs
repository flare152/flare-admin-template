//! Composition root: configuration, database roles and initialization, runtime roles, the
//! scheduler's job table, and the wiring of contexts and outbound adapters.
pub mod config;
pub mod initial;
pub mod project;
pub mod wire;

// Process roles are deployment concerns, not domain authorization roles.
use crate::bootstrap::initial::db_roles::LoginRole;
use std::{future::Future, time::Duration};
use tokio::{sync::watch, task::JoinSet};

/// Every essential component shares one stop signal and one drain deadline.
/// Returning (even successfully) before shutdown is an unexpected service exit.
/// Dropping/aborting the set cancels unfinished top-level tasks; main then exits
/// the runtime, including HTTP connection tasks owned internally by Axum.
pub async fn supervise(
    mut services: JoinSet<(&'static str, anyhow::Result<()>)>,
    stop: watch::Sender<bool>,
    shutdown: impl Future<Output = anyhow::Result<()>>,
    drain_budget: Duration,
) -> anyhow::Result<()> {
    anyhow::ensure!(!services.is_empty(), "no essential services registered");
    let mut outcome = tokio::select! {
        result = shutdown => result,
        result = services.join_next() => match result {
            Some(Ok((name, Ok(())))) => Err(anyhow::anyhow!("{name} exited before shutdown")),
            Some(Ok((name, Err(error)))) => Err(error.context(format!("{name} failed"))),
            Some(Err(error)) => Err(anyhow::anyhow!("essential service task failed: {error}")),
            None => Err(anyhow::anyhow!("essential services disappeared")),
        },
    };
    stop.send_replace(true);
    let drained = tokio::time::timeout(drain_budget, async {
        while let Some(result) = services.join_next().await {
            let error = match result {
                Ok((_, Ok(()))) => None,
                Ok((name, Err(error))) => {
                    Some(error.context(format!("{name} failed while draining")))
                }
                Err(error) => Some(anyhow::anyhow!(
                    "essential service task failed while draining: {error}"
                )),
            };
            if outcome.is_ok()
                && let Some(error) = error
            {
                outcome = Err(error);
            }
        }
    })
    .await;
    if drained.is_err() {
        services.abort_all();
        let message = format!("service drain exceeded {drain_budget:?}; unfinished tasks aborted");
        return match outcome {
            Ok(()) => Err(anyhow::anyhow!(message)),
            Err(error) => Err(error.context(message)),
        };
    }
    outcome
}

/// Observe both an already-sent stop and a closed sender without missing a wakeup.
pub async fn stopped(mut stop: watch::Receiver<bool>) {
    while !*stop.borrow_and_update() {
        if stop.changed().await.is_err() {
            break;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Api,
    Worker,
    All,
}

impl Role {
    pub fn runs_api(self) -> bool {
        matches!(self, Self::Api | Self::All)
    }

    pub fn runs_worker(self) -> bool {
        matches!(self, Self::Worker | Self::All)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Serve(Role),
    Initialize,
    /// Explicit one-shot creation of the initial persistent platform administrator.
    Bootstrap,
    /// Prints the cluster role SQL for an administrator (v4 R4); never connects to a database.
    DbRoles(crate::bootstrap::initial::db_roles::Logins),
    Help,
}

/// One line of alternatives separated by ` | `; the installer reads it to learn which
/// subcommands an image has.
pub const USAGE: &str = "flare-admin [--role=api|worker|all | initialize | bootstrap | db-roles [--api <role>] [--worker <role>] [--reader <role>] [--migrator <role>]]";

pub fn parse(args: impl IntoIterator<Item = String>) -> anyhow::Result<Command> {
    let args: Vec<_> = args.into_iter().collect();
    let role = match args.as_slice() {
        [] => return Ok(Command::Serve(Role::All)),
        [arg] if arg == "initialize" => return Ok(Command::Initialize),
        [arg] if arg == "bootstrap" => return Ok(Command::Bootstrap),
        [arg, rest @ ..] if arg == "db-roles" => return parse_db_roles(rest),
        [arg] if arg == "--help" || arg == "-h" => return Ok(Command::Help),
        [arg] if arg.starts_with("--role=") => &arg[7..],
        [flag, role] if flag == "--role" => role.as_str(),
        _ => anyhow::bail!("usage: {USAGE}"),
    };
    Ok(Command::Serve(match role {
        "api" => Role::Api,
        "worker" => Role::Worker,
        "all" => Role::All,
        _ => anyhow::bail!("role must be api, worker or all"),
    }))
}

/// `--api`, `--worker`, `--reader` and `--migrator <role>` (or `--flag=<role>`), each at most once,
/// any order, and no login for two of them.
fn parse_db_roles(args: &[String]) -> anyhow::Result<Command> {
    let mut logins = crate::bootstrap::initial::db_roles::Logins::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) => (flag, Some(value)),
            None => (arg.as_str(), None),
        };
        let slot = match flag {
            "--api" => &mut logins.api,
            "--worker" => &mut logins.worker,
            "--reader" => &mut logins.reader,
            "--migrator" => &mut logins.migrator,
            _ => anyhow::bail!("usage: {USAGE}"),
        };
        let value = match inline {
            Some(value) => value,
            None => args
                .next()
                .ok_or_else(|| anyhow::anyhow!("usage: {USAGE}"))?,
        };
        anyhow::ensure!(slot.is_none(), "usage: {USAGE}");
        *slot = Some(LoginRole::parse(flag, value)?);
    }
    anyhow::ensure!(
        logins.distinct(),
        "the api, worker, reader and migrator logins must be different roles"
    );
    Ok(Command::DbRoles(logins))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::pending;

    fn waiting_service(
        services: &mut JoinSet<(&'static str, anyhow::Result<()>)>,
        stop: watch::Receiver<bool>,
    ) {
        services.spawn(async move {
            stopped(stop).await;
            ("http", Ok(()))
        });
    }

    #[tokio::test]
    async fn normal_shutdown_drains_api_and_worker() {
        let (stop, receiver) = watch::channel(false);
        let mut services = JoinSet::new();
        waiting_service(&mut services, receiver.clone());
        services.spawn(async move {
            stopped(receiver).await;
            ("worker", Ok(()))
        });
        supervise(services, stop, async { Ok(()) }, Duration::from_secs(1))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn unexpected_worker_exit_stops_http_and_is_not_success() {
        for worker_fails in [false, true] {
            let (stop, receiver) = watch::channel(false);
            let mut services = JoinSet::new();
            waiting_service(&mut services, receiver.clone());
            services.spawn(async move {
                (
                    "worker",
                    if worker_fails {
                        Err(anyhow::anyhow!("fixture failure"))
                    } else {
                        Ok(())
                    },
                )
            });
            let error = supervise(services, stop, pending(), Duration::from_secs(1))
                .await
                .unwrap_err();
            assert!(error.to_string().contains("worker"));
            assert!(*receiver.borrow());
        }
    }

    #[tokio::test]
    async fn worker_panic_stops_http_and_is_not_success() {
        let (stop, receiver) = watch::channel(false);
        let mut services = JoinSet::new();
        waiting_service(&mut services, receiver.clone());
        services.spawn(async { panic!("fixture panic") });
        let error = supervise(services, stop, pending(), Duration::from_secs(1))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("task failed"));
        assert!(*receiver.borrow());
    }

    #[tokio::test]
    async fn http_failure_stops_worker() {
        let (stop, receiver) = watch::channel(false);
        let mut services = JoinSet::new();
        services.spawn(async move {
            stopped(receiver.clone()).await;
            ("worker", Ok(()))
        });
        services.spawn(async { ("http", Err(anyhow::anyhow!("fixture listener failure"))) });
        let error = supervise(services, stop, pending(), Duration::from_secs(1))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("http failed"));
    }

    #[tokio::test]
    async fn stuck_component_hits_shared_drain_deadline_and_is_cancelled() {
        let (stop, receiver) = watch::channel(false);
        let mut services = JoinSet::new();
        waiting_service(&mut services, receiver);
        let (dropped, observed) = tokio::sync::oneshot::channel::<()>();
        services.spawn(async move {
            let _drop_guard = dropped;
            pending::<(&'static str, anyhow::Result<()>)>().await
        });
        let error = supervise(services, stop, async { Ok(()) }, Duration::from_millis(1))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("drain exceeded"));
        // Cancellation is acknowledged, not just requested.
        assert!(
            tokio::time::timeout(Duration::from_secs(1), observed)
                .await
                .unwrap()
                .is_err()
        );
    }

    #[tokio::test]
    async fn drain_failure_and_signal_failure_are_not_reported_as_clean_shutdown() {
        let (stop, receiver) = watch::channel(false);
        let mut services = JoinSet::new();
        services.spawn(async move {
            stopped(receiver).await;
            ("worker", Err(anyhow::anyhow!("fixture finish failed")))
        });
        let error = supervise(services, stop, async { Ok(()) }, Duration::from_secs(1))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("failed while draining"));
        let (stop, receiver) = watch::channel(false);
        let mut services = JoinSet::new();
        waiting_service(&mut services, receiver);
        let error = supervise(
            services,
            stop,
            async { Err(anyhow::anyhow!("signal setup failed")) },
            Duration::from_secs(1),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("signal setup failed"));
    }

    #[tokio::test]
    async fn stop_before_poll_or_closed_sender_does_not_hang() {
        let (stop, receiver) = watch::channel(true);
        tokio::time::timeout(Duration::from_secs(1), stopped(receiver))
            .await
            .unwrap();
        drop(stop);
        let (stop, receiver) = watch::channel(false);
        drop(stop);
        tokio::time::timeout(Duration::from_secs(1), stopped(receiver))
            .await
            .unwrap();
    }

    fn command(args: &[&str]) -> anyhow::Result<Command> {
        parse(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn process_roles_are_explicit_and_fail_closed() {
        assert_eq!(command(&[]).unwrap(), Command::Serve(Role::All));
        assert_eq!(command(&["--role=api"]).unwrap(), Command::Serve(Role::Api));
        assert_eq!(
            command(&["--role", "worker"]).unwrap(),
            Command::Serve(Role::Worker)
        );
        assert_eq!(command(&["initialize"]).unwrap(), Command::Initialize);
        assert!(command(&["migrate"]).is_err());
        for args in [
            vec!["--role"],
            vec!["--role=unknown"],
            vec!["migrate", "--role=all"],
            vec!["--role=api", "--role=all"],
        ] {
            assert!(command(&args).is_err());
        }
        assert!(Role::Api.runs_api());
        assert!(!Role::Api.runs_worker());
        assert!(!Role::Worker.runs_api());
        assert!(Role::Worker.runs_worker());
        assert!(Role::All.runs_api() && Role::All.runs_worker());
    }

    #[test]
    fn bootstrap_command_is_explicit_and_has_no_implicit_application() {
        assert_eq!(command(&["bootstrap"]).unwrap(), Command::Bootstrap);
        for args in [
            vec!["bootstrap", "--prod-app-id"],
            vec!["bootstrap", "--prod-app-id=0"],
            vec!["bootstrap", "--prod-app-id", "app"],
            vec!["bootstrap", "--role=api"],
            vec!["bootstrap", "migrate"],
            vec!["--role=api", "bootstrap"],
            vec!["migrate", "bootstrap"],
        ] {
            assert!(command(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn db_roles_command_is_explicit_and_validates_role_names() {
        let role = |value: &str| Some(LoginRole::parse("--api", value).unwrap());
        let db_roles = |api: Option<&str>, worker: Option<&str>, migrator: Option<&str>| {
            Command::DbRoles(crate::bootstrap::initial::db_roles::Logins {
                api: api.and_then(role),
                worker: worker.and_then(role),
                reader: None,
                migrator: migrator.and_then(role),
            })
        };
        assert_eq!(command(&["db-roles"]).unwrap(), db_roles(None, None, None));
        assert_eq!(
            command(&["db-roles", "--api", "a", "--worker", "w", "--migrator", "m"]).unwrap(),
            db_roles(Some("a"), Some("w"), Some("m"))
        );
        assert_eq!(
            command(&["db-roles", "--migrator=m", "--worker=w", "--api=a"]).unwrap(),
            db_roles(Some("a"), Some("w"), Some("m"))
        );
        assert_eq!(
            command(&["db-roles", "--migrator", "flare_control_migrator"]).unwrap(),
            db_roles(None, None, Some("flare_control_migrator"))
        );
        for args in [
            vec!["db-roles", "--api"],
            vec!["db-roles", "--api="],
            vec!["db-roles", "--api", ""],
            vec!["db-roles", "--api", "--migrator", "m"],
            vec!["db-roles", "--api", "Bad"],
            vec!["db-roles", "--api", "r;DROP ROLE m"],
            vec!["db-roles", "--api", "r\"m"],
            vec!["db-roles", "--migrator", "platform_migrate"],
            vec!["db-roles", "--api", "platform_api"],
            vec!["db-roles", "--api", "r", "--api", "s"],
            vec!["db-roles", "--api", "r", "--worker", "r"],
            vec!["db-roles", "--runtime", "r"],
            vec!["db-roles", "--password", "x"],
            vec!["db-roles", "migrate"],
            vec!["migrate", "db-roles"],
            vec!["--role=api", "db-roles"],
        ] {
            assert!(command(&args).is_err(), "{args:?}");
        }
    }

    /// The installer splits the usage line into ` | ` alternatives and reads each first word.
    #[test]
    fn db_roles_usage_is_one_installer_alternative() {
        let alternatives: Vec<_> = USAGE
            .strip_prefix("flare-admin [")
            .and_then(|rest| rest.strip_suffix(']'))
            .unwrap()
            .split(" | ")
            .map(|alternative| alternative.split_whitespace().next().unwrap())
            .collect();
        assert_eq!(
            alternatives,
            [
                "--role=api|worker|all",
                "initialize",
                "bootstrap",
                "db-roles"
            ]
        );
    }
}
