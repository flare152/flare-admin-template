//! Runtime database pools per login (api, worker, reader). Platform runtime ownership, not schema
//! migration or an API authorization bypass.
use crate::bootstrap::Role;
use flare_admin_kernel::api::persistence::runtime_connect_options;
use sqlx::{PgPool, postgres::PgConnectOptions};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purpose {
    Api,
    Worker,
    /// Query routes: the `platform_reader` login, SELECT only (layout §3 C8).
    Reader,
}

impl Purpose {
    fn role(self) -> &'static str {
        match self {
            Self::Api => "platform_api",
            Self::Worker => "platform_worker",
            Self::Reader => "platform_reader",
        }
    }
    fn other(self) -> &'static str {
        match self {
            Self::Api | Self::Reader => "platform_worker",
            Self::Worker => "platform_api",
        }
    }
    fn max(self) -> u32 {
        match self {
            // The reader's 8 come out of the API's former 16, so Control's 24 stays within the
            // single-host PostgreSQL budget: commands on the API pool, queries on the reader.
            Self::Api => 8,
            Self::Worker => 8,
            Self::Reader => 8,
        }
    }
}

/// Normal all mode has two independent SQLx pools. API state never borrows the
/// worker pool; all task registries/captcha adapters are rebound for worker state.
pub struct RuntimePools {
    pub primary: PgPool,
    pub worker: Option<PgPool>,
    /// The query-route pool; present whenever the role serves the API.
    pub reader: Option<PgPool>,
}

fn options(url: &str) -> anyhow::Result<PgConnectOptions> {
    runtime_connect_options(url)
        .map_err(|_| anyhow::anyhow!("invalid Platform database configuration"))
}

fn same_authority(api: &PgConnectOptions, worker: &PgConnectOptions) -> bool {
    api.get_database()
        .is_some_and(|database| !database.is_empty())
        && api.get_host() == worker.get_host()
        && api.get_port() == worker.get_port()
        && api.get_socket() == worker.get_socket()
        && api.get_database() == worker.get_database()
        && api.get_username() != worker.get_username()
}

async fn connect(options: PgConnectOptions, purpose: Purpose) -> anyhow::Result<PgPool> {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(purpose.max())
        .acquire_timeout(Duration::from_secs(2))
        .connect_with(options)
        .await
        .map_err(|_| anyhow::anyhow!("Platform runtime database unavailable"))?;
    // No row, SQL, URL, driver detail or credential reaches a startup diagnostic.
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        sqlx::query_scalar::<_, bool>(
            "SELECT current_user=session_user AND NOT r.rolsuper AND NOT r.rolbypassrls
          AND NOT r.rolcreaterole AND NOT r.rolcreatedb AND NOT r.rolreplication
          AND pg_has_role(current_user,$1::name,'MEMBER')
          AND NOT pg_has_role(current_user,$2::name,'MEMBER')
          AND NOT pg_has_role(current_user,'platform_migrate','MEMBER')
          AND NOT EXISTS(SELECT 1 FROM pg_roles p
            WHERE pg_has_role(current_user,p.oid,'MEMBER') AND
              (p.rolsuper OR p.rolbypassrls OR p.rolcreaterole OR p.rolcreatedb OR p.rolreplication
               OR p.rolname NOT IN(current_user,$1::name)))
          AND NOT has_database_privilege(current_user,current_database(),'CREATE')
          AND NOT EXISTS(SELECT 1 FROM pg_namespace n WHERE n.nspname = ANY(ARRAY[
            'public','platform_kernel','platform_iam','platform_catalog','platform_audit',
            'platform_notices','platform_dictionary','platform_files','platform_asset'])
            AND has_schema_privilege(current_user,n.oid,'CREATE'))
          AND NOT EXISTS(SELECT 1 FROM pg_roles o WHERE o.rolname = ANY(ARRAY[
            'platform_kernel_owner','platform_iam_owner','platform_catalog_owner',
            'platform_audit_owner','platform_notices_owner','platform_dictionary_owner',
            'platform_files_owner','platform_asset_owner'])
            AND pg_has_role(current_user,o.oid,'MEMBER'))
         FROM pg_roles r WHERE r.rolname=current_user",
        )
        .bind(purpose.role())
        .bind(purpose.other())
        .fetch_one(&pool),
    )
    .await;
    if !matches!(result, Ok(Ok(true))) {
        pool.close().await;
        anyhow::bail!("Platform runtime database role rejected");
    }
    Ok(pool)
}

impl RuntimePools {
    pub async fn connect(
        role: Role,
        primary_url: &str,
        worker_url: Option<&str>,
        reader_url: Option<&str>,
    ) -> anyhow::Result<Self> {
        let primary_options = options(primary_url)?;
        // Serving the API needs it (main refuses to start without it); one-shot commands do not.
        let reader_options = if let Some(url) = reader_url.filter(|url| !url.trim().is_empty()) {
            let reader = options(url)?;
            anyhow::ensure!(
                same_authority(&primary_options, &reader),
                "Platform API/reader require one explicit database authority and distinct logins"
            );
            Some(reader)
        } else {
            None
        };
        let worker_options = if role == Role::All {
            let worker = options(worker_url.filter(|url| !url.trim().is_empty()).ok_or_else(
                || anyhow::anyhow!("all role requires FLARE_PLATFORM_WORKER_DATABASE_URL"),
            )?)?;
            anyhow::ensure!(
                same_authority(&primary_options, &worker),
                "Platform API/worker require one explicit database authority and distinct logins"
            );
            Some(worker)
        } else {
            None
        };
        let primary = connect(
            primary_options,
            if role.runs_api() {
                Purpose::Api
            } else {
                Purpose::Worker
            },
        )
        .await?;
        let worker = match worker_options {
            Some(worker) => match connect(worker, Purpose::Worker).await {
                Ok(pool) => Some(pool),
                Err(error) => {
                    primary.close().await;
                    return Err(error);
                }
            },
            None => None,
        };
        let reader = match reader_options {
            Some(reader) => match connect(reader, Purpose::Reader).await {
                Ok(pool) => Some(pool),
                Err(error) => {
                    primary.close().await;
                    if let Some(worker) = &worker {
                        worker.close().await;
                    }
                    return Err(error);
                }
            },
            None => None,
        };
        Ok(Self {
            primary,
            worker,
            reader,
        })
    }

    pub async fn close(&self) -> anyhow::Result<()> {
        tokio::time::timeout(Duration::from_secs(5), async {
            let worker = async {
                if let Some(worker) = &self.worker {
                    worker.close().await;
                }
            };
            let reader = async {
                if let Some(reader) = &self.reader {
                    reader.close().await;
                }
            };
            tokio::join!(self.primary.close(), worker, reader);
        })
        .await
        .map_err(|_| anyhow::anyhow!("Platform runtime pools did not close within 5s"))
    }
}

#[cfg(test)]
mod pool_tests {
    use super::*;
    #[test]
    fn authority_requires_same_host_port_socket_database_and_distinct_login() {
        let api = options("postgres://api@localhost:5432/platform").unwrap();
        for invalid in [
            "postgres://api@localhost:5432/platform",
            "postgres://worker@elsewhere:5432/platform",
            "postgres://worker@localhost:5433/platform",
            "postgres://worker@localhost:5432/other",
        ] {
            assert!(!same_authority(&api, &options(invalid).unwrap()));
        }
        assert!(same_authority(
            &api,
            &options("postgres://worker@localhost:5432/platform").unwrap()
        ));
        assert!(!same_authority(
            &options("postgres://api@localhost").unwrap(),
            &options("postgres://worker@localhost").unwrap()
        ));
    }
    #[tokio::test]
    async fn all_requires_worker_input_before_any_dial_and_errors_are_safe() {
        for worker in [None, Some(""), Some("postgres://same@127.0.0.1:1/platform")] {
            let error = RuntimePools::connect(
                Role::All,
                "postgres://same:private-password@127.0.0.1:1/platform",
                worker,
                None,
            )
            .await
            .err()
            .unwrap();
            assert!(!error.to_string().contains("private-password"));
        }
    }
    #[test]
    fn budgets_are_independent_not_one_shared_semaphore() {
        assert_eq!(Purpose::Api.max(), 8);
        assert_eq!(Purpose::Worker.max(), 8);
        assert_eq!(Purpose::Reader.max(), 8);
        assert_ne!(Purpose::Api.role(), Purpose::Worker.role());
    }

    #[tokio::test]
    #[ignore = "requires the explicitly owned fresh local runtime-pool fixture"]
    async fn actual_pg_roles_and_worker_pool_do_not_consume_api_capacity() {
        let url = std::env::var("FLARE_POOL_TEST_URL").expect("owned fixture required");
        let admin = PgPool::connect(&url).await.unwrap();
        let (database, marker): (String, Option<String>) = sqlx::query_as(
            "SELECT current_database(),shobj_description(oid,'pg_database') FROM pg_database WHERE datname=current_database()"
        ).fetch_one(&admin).await.unwrap();
        assert!(database.starts_with("flare_pool_test_"));
        assert_eq!(marker.as_deref(), Some("flare-runtime-pool-owned/v1"));
        // Fixed roles may only be created in this fresh owned cluster. CREATE
        // refuses preexisting roles; no ALTER/DROP of another developer's roles.
        for name in [
            "platform_api",
            "platform_worker",
            "platform_migrate",
            "platform_iam_owner",
            "platform_catalog_owner",
            "platform_audit_owner",
            "platform_notices_owner",
            "platform_dictionary_owner",
            "platform_files_owner",
            "platform_asset_owner",
            "platform_kernel_owner",
        ] {
            sqlx::raw_sql(&format!("CREATE ROLE {name} NOLOGIN"))
                .execute(&admin)
                .await
                .unwrap();
        }
        sqlx::raw_sql("CREATE ROLE r6_pool_api LOGIN; CREATE ROLE r6_pool_worker LOGIN; CREATE ROLE r6_pool_extra NOLOGIN; GRANT platform_api TO r6_pool_api; GRANT platform_worker TO r6_pool_worker;")
            .execute(&admin).await.unwrap();
        let base = reqwest::Url::parse(&url).unwrap();
        let role_url = |username| {
            let mut value = base.clone();
            value.set_username(username).unwrap();
            value.set_password(None).unwrap();
            value.to_string()
        };
        let api_url = role_url("r6_pool_api");
        let worker_url = role_url("r6_pool_worker");
        let pools = RuntimePools::connect(Role::All, &api_url, Some(&worker_url), None)
            .await
            .unwrap();
        let worker = pools.worker.as_ref().unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, String>("SELECT current_user")
                .fetch_one(&pools.primary)
                .await
                .unwrap(),
            "r6_pool_api"
        );
        assert_eq!(
            sqlx::query_scalar::<_, String>("SELECT current_user")
                .fetch_one(worker)
                .await
                .unwrap(),
            "r6_pool_worker"
        );
        let mut held = Vec::new();
        for _ in 0..8 {
            held.push(worker.acquire().await.unwrap());
        }
        assert!(matches!(
            worker.acquire().await,
            Err(sqlx::Error::PoolTimedOut)
        ));
        assert_eq!(
            tokio::time::timeout(
                Duration::from_secs(1),
                sqlx::query_scalar::<_, i32>("SELECT 7").fetch_one(&pools.primary)
            )
            .await
            .unwrap()
            .unwrap(),
            7
        );
        drop(held);
        assert_eq!(
            sqlx::query_scalar::<_, i32>("SELECT 9")
                .fetch_one(worker)
                .await
                .unwrap(),
            9
        );
        pools.close().await.unwrap();
        assert!(
            RuntimePools::connect(Role::Api, &url, None, None)
                .await
                .is_err(),
            "superuser cannot impersonate runtime"
        );
        for capability in [
            "platform_worker",
            "platform_migrate",
            "platform_iam_owner",
            "r6_pool_extra",
        ] {
            sqlx::raw_sql(&format!("GRANT {capability} TO r6_pool_api"))
                .execute(&admin)
                .await
                .unwrap();
            assert!(
                RuntimePools::connect(Role::Api, &api_url, None, None)
                    .await
                    .is_err()
            );
            sqlx::raw_sql(&format!("REVOKE {capability} FROM r6_pool_api"))
                .execute(&admin)
                .await
                .unwrap();
        }
        sqlx::raw_sql("ALTER ROLE platform_api BYPASSRLS")
            .execute(&admin)
            .await
            .unwrap();
        assert!(
            RuntimePools::connect(Role::Api, &api_url, None, None)
                .await
                .is_err()
        );
        sqlx::raw_sql("ALTER ROLE platform_api NOBYPASSRLS")
            .execute(&admin)
            .await
            .unwrap();
        let grant: String = sqlx::query_scalar(
            "SELECT format('GRANT CREATE ON DATABASE %I TO r6_pool_api',current_database())",
        )
        .fetch_one(&admin)
        .await
        .unwrap();
        sqlx::raw_sql(&grant).execute(&admin).await.unwrap();
        assert!(
            RuntimePools::connect(Role::Api, &api_url, None, None)
                .await
                .is_err()
        );
        let revoke: String = sqlx::query_scalar(
            "SELECT format('REVOKE CREATE ON DATABASE %I FROM r6_pool_api',current_database())",
        )
        .fetch_one(&admin)
        .await
        .unwrap();
        sqlx::raw_sql(&revoke).execute(&admin).await.unwrap();
        RuntimePools::connect(Role::Worker, &worker_url, None, None)
            .await
            .unwrap()
            .close()
            .await
            .unwrap();
        admin.close().await;
    }
}
