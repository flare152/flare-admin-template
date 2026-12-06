//! One fresh initial model. No old migration ledger/adoption or automatic DDL in serve.
use crate::bootstrap::wire::files::Backend;
use flare_admin_iam::api::PermissionCatalog;
use flare_admin_kernel::api::persistence::initial_schema as version;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool, Postgres, Transaction, pool::PoolConnection};

/// Session settings of the initializer's transaction, ahead of every context's model.
const PRELUDE: &str =
    "SET LOCAL search_path = pg_catalog,public;\nSET LOCAL check_function_bodies = false;\n";
/// Each context's `api::SCHEMA`, in dependency order: the kernel (shared helpers, the ID
/// sequence, jobs and settings), the tenant catalog, IAM, then the leaf contexts.
pub const SCHEMAS: [&str; 8] = [
    flare_admin_kernel::api::SCHEMA,
    flare_admin_tenancy::api::SCHEMA,
    flare_admin_iam::api::SCHEMA,
    flare_admin_audit::api::SCHEMA,
    flare_admin_notices::api::SCHEMA,
    flare_admin_dictionary::api::SCHEMA,
    flare_admin_files::api::SCHEMA,
    flare_admin_asset::api::SCHEMA,
];
/// Each context's `api::SEEDS`, run after every schema.
pub const SEED_PARTS: [&str; 2] = [flare_admin_kernel::api::SEEDS, flare_admin_iam::api::SEEDS];

/// The whole initial model: the prelude and every context's schema, concatenated.
pub fn sql() -> String {
    sql_for(Backend::Postgres)
}
fn sql_for(files: Backend) -> String {
    std::iter::once(PRELUDE)
        .chain(SCHEMAS)
        .chain(files.schema())
        .collect()
}
/// Every context's system rows.
pub fn seeds() -> String {
    seeds_for(Backend::Postgres)
}
fn seeds_for(files: Backend) -> String {
    SEED_PARTS.into_iter().chain(files.seeds()).collect()
}
pub fn digest() -> String {
    digest_for(Backend::Postgres)
}
fn digest_for(files: Backend) -> String {
    let mut value = Sha256::new();
    value.update(sql_for(files).as_bytes());
    value.update(b"\0");
    value.update(seeds_for(files).as_bytes());
    format!("{:x}", value.finalize())
}

pub async fn validate(pool: &PgPool, catalog: &PermissionCatalog) -> anyhow::Result<()> {
    validate_with_files(pool, catalog, Backend::Postgres).await
}

pub async fn validate_with_files(
    pool: &PgPool,
    catalog: &PermissionCatalog,
    files: Backend,
) -> anyhow::Result<()> {
    let mut connection = pool
        .acquire()
        .await
        .map_err(|_| anyhow::anyhow!("Platform initialization check unavailable"))?;
    validate_connection(&mut connection, catalog, files).await
}

async fn validate_connection(
    connection: &mut PgConnection,
    catalog: &PermissionCatalog,
    files: Backend,
) -> anyhow::Result<()> {
    let actual = version::digest(connection)
        .await
        .map_err(|_| anyhow::anyhow!("Platform requires its explicit fresh initializer"))?
        .ok_or_else(|| anyhow::anyhow!("Platform requires its explicit fresh initializer"))?;
    anyhow::ensure!(
        actual == digest_for(files),
        "Platform initial schema differs from this build"
    );
    flare_admin_iam::api::permission_catalog::validate(connection, catalog)
        .await
        .map_err(|_| anyhow::anyhow!("Platform initial permission catalog differs"))
}

/// Returns true only for the creating transaction; exact completed replay is read-only.
/// On a failed/unknown commit callers may retry: never truncate, reset or adopt data.
pub async fn initialize(
    connection: PoolConnection<Postgres>,
    catalog: &PermissionCatalog,
) -> anyhow::Result<bool> {
    initialize_with_files(connection, catalog, Backend::Postgres).await
}

pub async fn initialize_with_files(
    mut connection: PoolConnection<Postgres>,
    catalog: &PermissionCatalog,
    files: Backend,
) -> anyhow::Result<bool> {
    connection.close_on_drop();
    initialize_connection(&mut connection, &sql_for(files), catalog, files).await
}

async fn initialize_connection(
    connection: &mut PgConnection,
    sql: &str,
    catalog: &PermissionCatalog,
    files: Backend,
) -> anyhow::Result<bool> {
    use sqlx::Connection;
    let mut tx = connection
        .begin()
        .await
        .map_err(|_| anyhow::anyhow!("Platform initializer transaction unavailable"))?;
    let outcome = initialize_transaction(&mut tx, sql, catalog, files).await;
    match outcome {
        Ok(created) => {
            tx.commit().await.map_err(|_| {
                anyhow::anyhow!(
                    "Platform initialization commit unconfirmed; retry explicit initializer"
                )
            })?;
            Ok(created)
        }
        Err(error) => {
            let _ = tx.rollback().await;
            Err(error)
        }
    }
}

async fn initialize_transaction(
    tx: &mut Transaction<'_, Postgres>,
    sql: &str,
    catalog: &PermissionCatalog,
    files: Backend,
) -> anyhow::Result<bool> {
    // One bounded, atomic target initialization; does not run historical migrations.
    sqlx::raw_sql("SET LOCAL lock_timeout='2s'; SET LOCAL statement_timeout='30s';")
        .execute(&mut **tx)
        .await
        .map_err(|_| anyhow::anyhow!("Platform initializer budget unavailable"))?;
    sqlx::query("SELECT pg_advisory_xact_lock(5065494824365673544)")
        .execute(&mut **tx)
        .await
        .map_err(|_| anyhow::anyhow!("Platform initializer is busy"))?;
    let authorized: bool = sqlx::query_scalar(
        "SELECT current_user=session_user AND NOT r.rolsuper AND NOT r.rolbypassrls
         AND NOT r.rolcreaterole AND NOT r.rolcreatedb AND NOT r.rolreplication
         AND pg_has_role(current_user,'platform_migrate','MEMBER')
         AND NOT pg_has_role(current_user,'platform_api','MEMBER')
         AND NOT pg_has_role(current_user,'platform_worker','MEMBER')
         AND NOT pg_has_role(current_user,'platform_reader','MEMBER')
         FROM pg_roles r WHERE r.rolname=current_user",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| anyhow::anyhow!("Platform initializer role check unavailable"))?;
    anyhow::ensure!(
        authorized,
        "Platform initializer requires its isolated migrate login"
    );
    let completed = version::digest(tx)
        .await
        .map_err(|_| anyhow::anyhow!("Platform initializer state unavailable"))?;
    if let Some(base) = completed {
        // Explicit initialization may synchronize the code-owned directory, but never
        // adopt a different base schema, infer grants, or repair an old prototype.
        anyhow::ensure!(
            base == digest_for(files),
            "Platform initial schema differs from this build"
        );
        flare_admin_iam::api::permission_catalog::sync_in_transaction(tx, catalog).await?;
        validate_connection(tx, catalog, files).await?;
        return Ok(false);
    }
    let empty: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS(SELECT 1 FROM pg_namespace WHERE nspname NOT IN('public','information_schema')
           AND nspname NOT LIKE 'pg\\_%' ESCAPE '\\')
         AND NOT EXISTS(SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
           WHERE n.nspname='public' AND c.relkind IN('r','p','v','m','S','f'))
         AND NOT EXISTS(SELECT 1 FROM pg_proc p JOIN pg_namespace n ON n.oid=p.pronamespace
           WHERE n.nspname='public')"
    ).fetch_one(&mut **tx).await.map_err(|_| anyhow::anyhow!("Platform empty-database check unavailable"))?;
    anyhow::ensure!(
        empty,
        "Platform initializer refuses an existing database; use a new empty development database"
    );
    sqlx::raw_sql(sql).execute(&mut **tx).await.map_err(|_| {
        anyhow::anyhow!("Platform initial schema creation failed; transaction rolled back")
    })?;
    sqlx::raw_sql(&seeds_for(files))
        .execute(&mut **tx)
        .await
        .map_err(|_| {
            anyhow::anyhow!("Platform initial system seeds failed; transaction rolled back")
        })?;
    flare_admin_iam::api::permission_catalog::sync_in_transaction(tx, catalog)
        .await
        .map_err(|_| {
            anyhow::anyhow!("Platform initial permission catalog failed; transaction rolled back")
        })?;
    version::record(tx, &digest_for(files))
        .await
        .map_err(|_| anyhow::anyhow!("Platform initial version failed; transaction rolled back"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn single_initial_model_has_no_prototype_or_psql_commands() {
        let (sql, seeds) = (sql(), seeds());
        for retired in [
            "CREATE TABLE public._sqlx_migrations",
            "CREATE TABLE public.flare_dictionaries",
            "CREATE TABLE public.flare_files",
            "CREATE TABLE platform_iam.flare_iam_user_roles",
            "CREATE TABLE platform_iam.tenant_superusers",
            "CREATE TABLE platform_iam.flare_iam_http_route_policies",
        ] {
            assert!(!sql.contains(retired));
        }
        assert!(!sql.lines().any(|line| line.starts_with('\\')));
        assert!(!sql.contains("SET statement_timeout = 0"));
        assert!(sql.contains("CREATE TABLE platform_iam.role_bindings"));
        assert!(sql.contains("CREATE TABLE platform_kernel.initial_schema"));
        assert_eq!(digest().len(), 64);
        assert!(!seeds.contains("INSERT INTO platform_iam.flare_iam_employees"));
        // Each context ships only its own schemas: no part names another context's schema
        // in a CREATE.
        for (part, owner) in SCHEMAS.iter().zip([
            "kernel",
            "catalog",
            "iam",
            "audit",
            "notices",
            "dictionary",
            "files",
            "asset",
        ]) {
            for created in part
                .lines()
                .filter_map(|line| line.strip_prefix("CREATE SCHEMA "))
            {
                assert!(
                    created.starts_with(&format!("platform_{owner}")),
                    "{owner} creates {created}"
                );
            }
        }
    }

    /// Each context seeded its own handlers, and the registry holds the database invariant: an
    /// unregistered handler, a platform-only handler on a tenant job and a tenant-only handler
    /// on a platform job are all refused. Rolled back.
    async fn handler_registry(migrator: &PgPool) {
        let registered: Vec<(String, bool)> = sqlx::query_as(
            "SELECT handler::text,platform FROM platform_kernel.job_handlers ORDER BY 1",
        )
        .fetch_all(migrator)
        .await
        .unwrap();
        assert_eq!(
            registered,
            [
                ("iam_retention".into(), true),
                ("role_bundle_publish".into(), true),
                ("system.heartbeat".into(), true),
            ]
        );
        let mut tx = migrator.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO platform_kernel.job_handlers VALUES('initial.tenant_probe',false)",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        let insert = "INSERT INTO platform_kernel.flare_jobs(tenant_id,name,handler,cron,next_run_at) VALUES($1,$2,$3,'0 * * * * *',0)";
        for (owner, handler, accepted) in [
            ("1", "initial.tenant_probe", true),
            ("*", "initial.unregistered", false),
            ("1", "initial.unregistered", false),
            ("1", "system.heartbeat", false),
            ("*", "initial.tenant_probe", false),
        ] {
            let mut probe = sqlx::Acquire::begin(&mut *tx).await.unwrap();
            let result = sqlx::query(insert)
                .bind(owner)
                .bind(format!("probe-{owner}-{handler}"))
                .bind(handler)
                .execute(&mut *probe)
                .await;
            probe.rollback().await.unwrap();
            let refused = result
                .as_ref()
                .err()
                .and_then(|error| error.as_database_error())
                .and_then(|error| error.code())
                .is_some_and(|code| code == "23503");
            assert_eq!(
                (result.is_ok(), refused),
                (accepted, !accepted),
                "{owner}/{handler}"
            );
        }
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    #[ignore = "requires a fresh owned local initial-schema PG cluster"]
    async fn fresh_schema_atomic_bootstrap_and_runtime_purposes() {
        use flare_admin_iam::api::{IamKeys, initialization};
        let host = crate::bootstrap::wire::iam::host().unwrap();
        let catalog = &*host.catalog;
        let url = std::env::var("FLARE_INITIAL_TEST_URL").expect("fresh owned fixture required");
        let admin = PgPool::connect(&url).await.unwrap();
        let database:String=sqlx::query_scalar("SELECT current_database() WHERE current_database() LIKE 'flare_initial_test_%' AND shobj_description((SELECT oid FROM pg_database WHERE datname=current_database()),'pg_database')='flare-initial-owned/v1'")
            .fetch_one(&admin).await.unwrap();
        assert!(database.starts_with("flare_initial_test_"));
        let mut base = reqwest::Url::parse(&url).unwrap();
        base.set_username("platform_migrate").unwrap();
        base.set_password(None).unwrap();
        let migrator = PgPool::connect(base.as_str()).await.unwrap();
        assert!(
            initialize(admin.acquire().await.unwrap(), catalog)
                .await
                .is_err()
        );
        sqlx::query("CREATE TABLE public.keep_me(value integer)")
            .execute(&migrator)
            .await
            .unwrap();
        assert!(
            initialize(migrator.acquire().await.unwrap(), catalog)
                .await
                .is_err()
        );
        sqlx::query("INSERT INTO public.keep_me VALUES(7)")
            .execute(&migrator)
            .await
            .unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i32>("SELECT value FROM public.keep_me")
                .fetch_one(&migrator)
                .await
                .unwrap(),
            7
        );
        sqlx::query("DROP TABLE public.keep_me")
            .execute(&migrator)
            .await
            .unwrap();
        let bad = format!("{}\nSELECT 1/0;", sql());
        assert!(
            initialize_connection(
                &mut migrator.acquire().await.unwrap(),
                &bad,
                catalog,
                Backend::Postgres
            )
            .await
            .is_err()
        );
        let absent: bool = sqlx::query_scalar("SELECT to_regnamespace('platform_iam') IS NULL")
            .fetch_one(&migrator)
            .await
            .unwrap();
        assert!(
            absent,
            "DDL must roll back together, not leave a half initial model"
        );
        assert!(
            initialize(migrator.acquire().await.unwrap(), catalog)
                .await
                .unwrap()
        );
        assert!(
            !initialize(migrator.acquire().await.unwrap(), catalog)
                .await
                .unwrap()
        );
        // The concatenated context parts installed every context schema and its read views.
        let schemas: Vec<String> = sqlx::query_scalar(
            "SELECT nspname::text FROM pg_namespace WHERE starts_with(nspname,'platform_') ORDER BY 1",
        )
        .fetch_all(&migrator)
        .await
        .unwrap();
        assert_eq!(
            schemas,
            [
                "platform_asset",
                "platform_audit",
                "platform_audit_read",
                "platform_catalog",
                "platform_catalog_read",
                "platform_dictionary",
                "platform_files",
                "platform_iam",
                "platform_iam_read",
                "platform_kernel",
                "platform_kernel_read",
                "platform_notices"
            ]
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM platform_iam.id_leases")
                .fetch_one(&migrator)
                .await
                .unwrap(),
            512
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM platform_kernel.flare_jobs WHERE tenant_id='*' AND enabled"
            )
            .fetch_one(&migrator)
            .await
            .unwrap(),
            3,
            "every platform-only handler of seeds.sql"
        );
        handler_registry(&migrator).await;
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM platform_iam.flare_iam_employees")
                .fetch_one(&migrator)
                .await
                .unwrap(),
            0
        );
        // The template's own registry matches what its contexts seeded.
        let registry = crate::bootstrap::wire::scheduler::registry(
            migrator.clone(),
            crate::bootstrap::wire::iam::host().unwrap(),
            std::sync::Arc::new(IamKeys::ed25519("iam-1", &[7; 32])),
        )
        .unwrap();
        flare_admin_kernel::api::scheduler::infrastructure::verify_registered(
            &mut migrator.acquire().await.unwrap(),
            &registry,
        )
        .await
        .unwrap();
        let _lease = flare_admin_iam::api::initialize(migrator.clone())
            .await
            .unwrap();
        let key = ed25519_dalek::SigningKey::from_bytes(&[42; 32]);
        let keys = IamKeys::ed25519("iam-1", key.verifying_key().as_bytes());
        sqlx::raw_sql("CREATE FUNCTION platform_iam.initial_test_fail() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'owned initial bootstrap failure'; END $$; CREATE TRIGGER initial_test_fail BEFORE INSERT ON platform_iam.role_change_events FOR EACH ROW EXECUTE FUNCTION platform_iam.initial_test_fail();")
            .execute(&migrator).await.unwrap();
        assert!(
            initialization::initialize(
                &migrator,
                &host,
                "initial_owner",
                "owned-initial-password",
                &keys,
            )
            .await
            .is_err()
        );
        for table in [
            "platform_iam.flare_iam_employees",
            "platform_iam.flare_iam_roles",
            "platform_iam.role_bindings",
            "platform_iam.role_change_events",
        ] {
            assert_eq!(
                sqlx::query_scalar::<_, i64>(&format!("SELECT count(*) FROM {table}"))
                    .fetch_one(&migrator)
                    .await
                    .unwrap(),
                0
            );
        }
        sqlx::raw_sql("DROP TRIGGER initial_test_fail ON platform_iam.role_change_events; DROP FUNCTION platform_iam.initial_test_fail();")
            .execute(&migrator).await.unwrap();
        let owner = initialization::initialize(
            &migrator,
            &host,
            "initial_owner",
            "owned-initial-password",
            &keys,
        )
        .await
        .unwrap();
        assert!(owner.created && owner.must_change_password);
        let replay = initialization::initialize(
            &migrator,
            &host,
            "initial_owner",
            "owned-initial-password",
            &keys,
        )
        .await
        .unwrap();
        assert!(!replay.created);
        assert_eq!(replay.admin_id, owner.admin_id);
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM platform_iam.flare_iam_roles WHERE scope_type='platform' AND builtin_key IS NOT NULL").fetch_one(&migrator).await.unwrap(),3,"platform_admin, platform_auditor and security_officer of the catalog");
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM platform_iam.role_bindings WHERE subject_id=$1"
            )
            .bind(&owner.admin_id)
            .fetch_one(&migrator)
            .await
            .unwrap(),
            1
        );
        let mut api = base.clone();
        api.set_username("platform_api").unwrap();
        let mut worker = base.clone();
        worker.set_username("platform_worker").unwrap();
        let pools = crate::bootstrap::wire::pools::RuntimePools::connect(
            crate::bootstrap::Role::All,
            api.as_str(),
            Some(worker.as_str()),
            None,
        )
        .await
        .unwrap();
        validate(&pools.primary, catalog).await.unwrap();
        let cross_context_keys: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_constraint c JOIN pg_class child ON child.oid=c.conrelid JOIN pg_namespace n ON n.oid=child.relnamespace JOIN pg_class parent ON parent.oid=c.confrelid WHERE c.contype='f' AND n.nspname LIKE 'platform_%' AND child.relnamespace<>parent.relnamespace")
            .fetch_one(&migrator).await.unwrap();
        assert_eq!(
            cross_context_keys, 0,
            "context owners must compose through their adapters"
        );
        let public_functions: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_proc p JOIN pg_namespace n ON n.oid=p.pronamespace CROSS JOIN LATERAL aclexplode(COALESCE(p.proacl,acldefault('f',p.proowner))) a WHERE n.nspname LIKE 'platform_%' AND a.grantee=0 AND a.privilege_type='EXECUTE'")
            .fetch_one(&migrator).await.unwrap();
        assert_eq!(
            public_functions, 0,
            "runtime functions have no anonymous entry point"
        );

        validate(pools.worker.as_ref().unwrap(), catalog)
            .await
            .unwrap();
        let checked = initialization::require_initialized(&pools.primary)
            .await
            .unwrap();
        assert_eq!(checked.admin_id, owner.admin_id);
        assert!(
            initialize(pools.primary.acquire().await.unwrap(), catalog)
                .await
                .is_err()
        );
        sqlx::query("SELECT count(*) FROM platform_iam.staff_mail_outbox")
            .fetch_one(pools.worker.as_ref().unwrap())
            .await
            .unwrap();
        pools.close().await.unwrap();
        migrator.close().await;
        admin.close().await;
    }
}
