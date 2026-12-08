//! Focused real-PG integration; the driver owns a fresh formally migrated DB and its login.
//! This does not test HTTP, RoleBundle grants or the container release.
use flare_admin_iam::api::permission_catalog;
use sqlx::{Connection, PgConnection, PgPool};
use std::time::{Duration, Instant};

type Checked<T> = Result<T, &'static str>;

/// The template's catalog, shared by the spawned synchronizers.
static IAM: std::sync::LazyLock<flare_admin_iam::api::IamHost> =
    std::sync::LazyLock::new(|| flare_admin::bootstrap::wire::iam::host().unwrap());

fn checked<T, E>(result: Result<T, E>, id: &'static str) -> Checked<T> {
    result.map_err(|_| id)
}
fn require(condition: bool, id: &'static str) -> Checked<()> {
    if condition { Ok(()) } else { Err(id) }
}
fn pass(id: &'static str) {
    println!("{id} PASS");
}

async fn snapshot(connection: &mut PgConnection) -> Checked<String> {
    checked(
        sqlx::query_scalar(
            "SELECT json_build_object('permissions',(SELECT json_agg(p ORDER BY id)
         FROM platform_iam.flare_iam_permissions p),'receipt',(SELECT json_agg(s)
         FROM platform_iam.catalog_state s))::text",
        )
        .fetch_one(connection)
        .await,
        "CDIR snapshot unavailable",
    )
}
async fn sequences(connection: &mut PgConnection) -> Checked<String> {
    checked(sqlx::query_scalar(
        "SELECT COALESCE(json_agg(s ORDER BY schemaname,sequencename)::text,'[]')
         FROM pg_catalog.pg_sequences s WHERE schemaname='public' OR schemaname LIKE 'platform\\_%'",
    ).fetch_one(connection).await, "CDIR sequence snapshot unavailable")
}
async fn execute(connection: &mut PgConnection, sql: &str) -> Checked<()> {
    checked(
        sqlx::raw_sql(sql).execute(connection).await,
        "CDIR fixture SQL failed",
    )?;
    Ok(())
}
async fn synchronize(pool: &PgPool) -> anyhow::Result<()> {
    permission_catalog::sync(pool.acquire().await?, &IAM.catalog).await
}
async fn run() -> Checked<()> {
    let admin_url = checked(
        std::env::var("PERMISSION_CATALOG_ADMIN_URL"),
        "CDIR admin missing",
    )?;
    let runtime_url = checked(
        std::env::var("PERMISSION_CATALOG_RUNTIME_URL"),
        "CDIR runtime missing",
    )?;
    let owner = checked(
        std::env::var("PERMISSION_CATALOG_OWNER"),
        "CDIR owner missing",
    )?;
    let mut admin = checked(
        PgConnection::connect(&admin_url).await,
        "CDIR admin connect failed",
    )?;
    let (database, comment): (String, String) = checked(
        sqlx::query_as(
            "SELECT current_database(),shobj_description(oid,'pg_database')
         FROM pg_database WHERE datname=current_database()",
        )
        .fetch_one(&mut admin)
        .await,
        "CDIR ownership query failed",
    )?;
    require(
        database
            .strip_prefix("flare_catalog_test_")
            .is_some_and(|v| v.len() == 16 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            && comment == owner
            && owner == format!("codex-r4-permission-catalog:{database}"),
        "CDIR refuses non-owned database",
    )?;
    let mut runtime = checked(
        PgConnection::connect(&runtime_url).await,
        "CDIR runtime connect failed",
    )?;
    let pool = checked(
        sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&admin_url)
            .await,
        "CDIR migrator pool connect failed",
    )?;
    let runtime_pool = checked(
        sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&runtime_url)
            .await,
        "CDIR runtime pool connect failed",
    )?;
    let same: String = checked(
        sqlx::query_scalar("SELECT current_database()")
            .fetch_one(&mut runtime)
            .await,
        "CDIR runtime identity failed",
    )?;
    require(same == database, "CDIR runtime wrong database")?;
    checked(
        permission_catalog::validate(&mut admin, &IAM.catalog).await,
        "CDIR initial admin validation failed",
    )?;
    checked(
        permission_catalog::validate(&mut runtime, &IAM.catalog).await,
        "CDIR initial runtime validation failed",
    )?;
    pass("CDIR001");

    let before = snapshot(&mut admin).await?;
    let before_sequences = sequences(&mut admin).await?;
    checked(synchronize(&pool).await, "CDIR matching sync failed")?;
    checked(synchronize(&pool).await, "CDIR second matching sync failed")?;
    require(
        before == snapshot(&mut admin).await? && before_sequences == sequences(&mut admin).await?,
        "CDIR matching replay mutated rows or sequences",
    )?;
    pass("CDIR002");

    let (read, write): (bool, bool) = checked(
        sqlx::query_as(
            "SELECT has_table_privilege(current_user,'platform_iam.catalog_state','SELECT'),
         has_table_privilege(current_user,'platform_iam.catalog_state',
           'INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER')",
        )
        .fetch_one(&mut runtime)
        .await,
        "CDIR privilege query failed",
    )?;
    require(read && !write, "CDIR runtime receipt privileges invalid")?;
    let rejected = sqlx::query("UPDATE platform_iam.catalog_state SET synced_at=0")
        .execute(&mut runtime)
        .await;
    require(
        rejected
            .err()
            .and_then(|e| {
                e.as_database_error()
                    .and_then(|e| e.code())
                    .map(|code| code == "42501")
            })
            .unwrap_or(false),
        "CDIR runtime write not denied",
    )?;
    require(
        before == snapshot(&mut admin).await?,
        "CDIR rejected write had effects",
    )?;
    pass("CDIR003");

    execute(
        &mut admin,
        "UPDATE platform_iam.catalog_state SET catalog_sha256=repeat('0',64)",
    )
    .await?;
    require(
        permission_catalog::validate(&mut runtime, &IAM.catalog)
            .await
            .is_err(),
        "CDIR stale receipt accepted",
    )?;
    let stale = snapshot(&mut admin).await?;
    require(
        synchronize(&runtime_pool).await.is_err(),
        "CDIR runtime repaired stale receipt",
    )?;
    require(
        stale == snapshot(&mut admin).await?,
        "CDIR runtime stale sync mutated rows",
    )?;
    pass("CDIR004");
    // Own fixture only: preserve customized metadata while the migrator repairs the hash.
    execute(
        &mut admin,
        "UPDATE platform_iam.flare_iam_permissions SET name='Fixture display label'
        WHERE code='admin:dictionaries'",
    )
    .await?;
    checked(synchronize(&pool).await, "CDIR stale receipt repair failed")?;
    let label: String = checked(
        sqlx::query_scalar(
            "SELECT name FROM platform_iam.flare_iam_permissions
        WHERE code='admin:dictionaries'",
        )
        .fetch_one(&mut admin)
        .await,
        "CDIR label unavailable",
    )?;
    require(
        label == "Fixture display label",
        "CDIR sync overwrote metadata",
    )?;
    pass("CDIR005");

    // All current route codes may already exist in the formal seed. Preserve the row/ID
    // (and its FK references), but rename one code in this exclusively owned fixture.
    // This produces a missing directory code without deleting a bound permission.
    let code = "admin:dictionaries";
    checked(
        sqlx::query("UPDATE platform_iam.flare_iam_permissions SET code='fixture:retained:dictionaries' WHERE code=$1")
            .bind(code)
            .execute(&mut admin)
            .await,
        "CDIR fixture code rename failed",
    )?;
    require(
        permission_catalog::validate(&mut runtime, &IAM.catalog)
            .await
            .is_err(),
        "CDIR missing code accepted",
    )?;
    pass("CDIR006");

    execute(
        &mut admin,
        "UPDATE platform_iam.catalog_state SET catalog_sha256=repeat('0',64);
      CREATE FUNCTION platform_iam.fixture_catalog_failure() RETURNS trigger LANGUAGE plpgsql AS
      $$ BEGIN RAISE EXCEPTION 'owned fixture injected failure'; END $$;
      CREATE TRIGGER fixture_catalog_failure BEFORE INSERT ON platform_iam.flare_iam_permissions
        FOR EACH ROW EXECUTE FUNCTION platform_iam.fixture_catalog_failure()",
    )
    .await?;
    let failed_before = snapshot(&mut admin).await?;
    require(
        synchronize(&pool).await.is_err(),
        "CDIR injected failure accepted",
    )?;
    require(
        failed_before == snapshot(&mut admin).await?,
        "CDIR failed transaction partially committed",
    )?;
    // PostgreSQL sequences are nontransactional: do not claim sequence rollback on failure.
    execute(
        &mut admin,
        "DROP TRIGGER fixture_catalog_failure ON platform_iam.flare_iam_permissions;
      DROP FUNCTION platform_iam.fixture_catalog_failure()",
    )
    .await?;
    pass("CDIR007");

    let mut blocker = checked(
        PgConnection::connect(&admin_url).await,
        "CDIR blocker connect failed",
    )?;
    let mut block_tx = checked(blocker.begin().await, "CDIR blocker begin failed")?;
    checked(
        sqlx::query("LOCK TABLE platform_iam.flare_iam_permissions IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *block_tx)
            .await,
        "CDIR blocker lock failed",
    )?;
    let started = Instant::now();
    let result = checked(
        tokio::time::timeout(Duration::from_secs(6), synchronize(&pool)).await,
        "CDIR default lock wait unbounded",
    )?;
    require(
        result.is_err() && started.elapsed() < Duration::from_secs(5),
        "CDIR lock budget failed",
    )?;
    require(
        failed_before == snapshot(&mut admin).await?,
        "CDIR lock failure partially committed",
    )?;
    pass("CDIR008");
    // Establish the actual server-side wait before cancelling the owned connection.
    let mut cancel_connection = checked(pool.acquire().await, "CDIR cancel acquire failed")?;
    let cancel_pid: i32 = checked(
        sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *cancel_connection)
            .await,
        "CDIR cancel PID unavailable",
    )?;
    let cancel_task = tokio::spawn(permission_catalog::sync(cancel_connection, &IAM.catalog));
    checked(
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let waiting: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM pg_stat_activity
              WHERE pid=$1 AND wait_event_type='Lock' AND wait_event='relation')",
                )
                .bind(cancel_pid)
                .fetch_one(&mut admin)
                .await?;
                if waiting {
                    return Ok::<_, sqlx::Error>(());
                }
                tokio::task::yield_now().await;
            }
        })
        .await,
        "CDIR real cancel wait not observed",
    )?
    .map_err(|_| "CDIR cancel wait query failed")?;
    cancel_task.abort();
    require(
        cancel_task.await.is_err_and(|error| error.is_cancelled()),
        "CDIR task was not cancelled",
    )?;
    checked(
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let retired: bool = sqlx::query_scalar(
                    "SELECT NOT EXISTS(SELECT 1 FROM pg_stat_activity WHERE pid=$1)",
                )
                .bind(cancel_pid)
                .fetch_one(&mut admin)
                .await?;
                if retired {
                    return Ok::<_, sqlx::Error>(());
                }
                tokio::task::yield_now().await;
            }
        })
        .await,
        "CDIR cancelled physical session did not retire",
    )?
    .map_err(|_| "CDIR retirement query failed")?;
    require(
        failed_before == snapshot(&mut admin).await?,
        "CDIR cancellation partially committed",
    )?;
    pass("CDIR009");
    let mut stricter = checked(pool.acquire().await, "CDIR strict acquire failed")?;
    execute(
        &mut stricter,
        "SET lock_timeout='100ms'; SET statement_timeout='1000ms'",
    )
    .await?;
    let started = Instant::now();
    let result = checked(
        tokio::time::timeout(
            Duration::from_secs(3),
            permission_catalog::sync(stricter, &IAM.catalog),
        )
        .await,
        "CDIR inherited lock wait unbounded",
    )?;
    require(
        result.is_err() && started.elapsed() < Duration::from_secs(2),
        "CDIR stricter budget lost",
    )?;
    let mut fresh_connection = checked(pool.acquire().await, "CDIR fresh acquire failed")?;
    let budgets: (String, String) = checked(
        sqlx::query_as(
            "SELECT current_setting('lock_timeout'),current_setting('statement_timeout')",
        )
        .fetch_one(&mut *fresh_connection)
        .await,
        "CDIR budgets unavailable",
    )?;
    require(
        budgets == ("0".into(), "0".into()),
        "CDIR local budgets leaked",
    )?;
    drop(fresh_connection);
    checked(block_tx.rollback().await, "CDIR blocker rollback failed")?;
    checked(synchronize(&pool).await, "CDIR recovery sync failed")?;
    checked(
        permission_catalog::validate(&mut runtime, &IAM.catalog).await,
        "CDIR recovered runtime failed",
    )?;
    pass("CDIR010");
    let repaired = snapshot(&mut admin).await?;
    let repaired_seq = sequences(&mut admin).await?;
    checked(synchronize(&pool).await, "CDIR recovered replay failed")?;
    require(
        repaired == snapshot(&mut admin).await? && repaired_seq == sequences(&mut admin).await?,
        "CDIR recovered replay mutated state",
    )?;
    pass("CDIR011");
    let permissions_before: String = checked(
        sqlx::query_scalar(
            "SELECT json_agg(p ORDER BY id)::text FROM platform_iam.flare_iam_permissions p",
        )
        .fetch_one(&mut admin)
        .await,
        "CDIR automatic metadata snapshot failed",
    )?;
    execute(
        &mut admin,
        "UPDATE platform_iam.catalog_state SET catalog_sha256=repeat('0',64)",
    )
    .await?;
    require(
        flare_admin::bootstrap::initial::schema::validate(&pool, &IAM.catalog)
            .await
            .is_err(),
        "CDIR serving must reject a stale directory",
    )?;
    let stale: String = checked(
        sqlx::query_scalar("SELECT catalog_sha256 FROM platform_iam.catalog_state")
            .fetch_one(&mut admin)
            .await,
        "CDIR stale directory readback",
    )?;
    require(
        stale == "0".repeat(64),
        "CDIR serving silently repaired the directory",
    )?;
    checked(
        synchronize(&pool).await,
        "CDIR explicit directory synchronization failed",
    )?;
    pool.close().await;
    runtime_pool.close().await;
    checked(
        permission_catalog::validate(&mut runtime, &IAM.catalog).await,
        "CDIR automatic receipt invalid",
    )?;
    let permissions_after: String = checked(
        sqlx::query_scalar(
            "SELECT json_agg(p ORDER BY id)::text FROM platform_iam.flare_iam_permissions p",
        )
        .fetch_one(&mut admin)
        .await,
        "CDIR automatic metadata readback failed",
    )?;
    require(
        permissions_before == permissions_after,
        "CDIR automatic mode changed directory metadata",
    )?;
    pass("CDIR012");
    builtin_roles(&admin_url, &runtime_url).await?;
    upgrade_extends_seeded_roles(&admin_url).await?;
    Ok(())
}

/// The template catalog with a host's extra platform (`sre`) and tenant (`im_admin`) roles.
fn host_catalog() -> flare_admin_iam::api::PermissionCatalog {
    let mut document: serde_json::Value =
        serde_json::from_str(flare_admin::bootstrap::wire::iam::PERMISSION_CATALOG).unwrap();
    let roles = document["builtin_roles"].as_array_mut().unwrap();
    roles.push(
        serde_json::json!({"key":"sre","name":"SRE","scope_type":"platform",
        "restrict_to_pool":false,"allow":[{"kind":"read"}],"deny":[]}),
    );
    roles.push(
        serde_json::json!({"key":"im_admin","name":"IM admin","scope_type":"tenant",
        "restrict_to_pool":true,"allow":[{"kind":"pool"}],"deny":[]}),
    );
    flare_admin_iam::api::PermissionCatalog::parse(document.to_string().leak()).unwrap()
}

fn sqlstate(result: Result<sqlx::postgres::PgQueryResult, sqlx::Error>) -> Option<String> {
    result
        .err()?
        .as_database_error()?
        .code()
        .map(|code| code.into_owned())
}

/// Built-in roles come from the catalog: the sync writes them, the roles table only accepts a
/// synchronized key at its declared scope, validation flags drift, and the template's own
/// directory is restored at the end.
async fn builtin_roles(admin_url: &str, runtime_url: &str) -> Checked<()> {
    let host = host_catalog();
    let migrator = checked(PgPool::connect(admin_url).await, "CBR migrator connect")?;
    let keys = |pool: PgPool| async move {
        checked(
            sqlx::query_scalar::<_, String>(
                "SELECT key||' '||scope_type FROM platform_iam.builtin_roles ORDER BY key COLLATE \"C\"",
            )
            .fetch_all(&pool)
            .await,
            "CBR builtin rows",
        )
    };
    let template_rows = keys(migrator.clone()).await?;
    require(
        template_rows
            == [
                "platform_admin platform",
                "platform_auditor platform",
                "security_officer platform",
                "tenant_admin tenant",
                "tenant_owner tenant",
                "viewer tenant",
            ],
        "CBR001 template built-in roles not synchronized",
    )?;
    let mut runtime = checked(
        PgConnection::connect(runtime_url).await,
        "CBR runtime connect",
    )?;
    let (read, write): (bool, bool) = checked(
        sqlx::query_as(
            "SELECT has_table_privilege(current_user,'platform_iam.builtin_roles','SELECT'),
             has_table_privilege(current_user,'platform_iam.builtin_roles',
               'INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER')",
        )
        .fetch_one(&mut runtime)
        .await,
        "CBR runtime privileges",
    )?;
    checked(runtime.close().await, "CBR runtime close")?;
    require(read && !write, "CBR001 runtime may write built-in roles")?;
    pass("CBR001");

    // Seeding a catalog whose built-in roles were never synchronized is refused.
    let mut tx = checked(migrator.begin().await, "CBR seed transaction")?;
    let mut fence = checked(
        flare_admin_iam::api::RoleBundleTransaction::lock(&mut tx).await,
        "CBR seed lock",
    )?;
    require(
        matches!(
            flare_admin_iam::api::role_bindings::seed_new_defaults(&mut fence, &host).await,
            Err(flare_admin_kernel::api::Error::Conflict(_))
        ),
        "CBR002 seeding ran before the catalog sync",
    )?;
    checked(tx.rollback().await, "CBR seed rollback")?;
    pass("CBR002");

    // The host catalog synchronizes its extra roles and seeds them: the platform role directly,
    // the tenant role into an existing tenant.
    checked(
        permission_catalog::sync(checked(migrator.acquire().await, "CBR acquire")?, &host).await,
        "CBR003 host catalog sync failed",
    )?;
    require(
        keys(migrator.clone()).await?.len() == 8
            && permission_catalog::validate(
                &mut *checked(migrator.acquire().await, "CBR acquire")?,
                &host,
            )
            .await
            .is_ok()
            && permission_catalog::validate(
                &mut *checked(migrator.acquire().await, "CBR acquire")?,
                &IAM.catalog,
            )
            .await
            .is_err(),
        "CBR003 validation does not follow the built-in roles",
    )?;
    let mut tx = checked(migrator.begin().await, "CBR host seed transaction")?;
    checked(
        sqlx::query("INSERT INTO platform_catalog.tenants(id,code,name) VALUES('19000001','cbr-tenant','fixture')")
            .execute(&mut *tx)
            .await,
        "CBR tenant fixture",
    )?;
    let mut fence = checked(
        flare_admin_iam::api::RoleBundleTransaction::lock(&mut tx).await,
        "CBR host seed lock",
    )?;
    checked(
        flare_admin_iam::api::role_bindings::seed_new_defaults(&mut fence, &host).await,
        "CBR003 host seed failed",
    )?;
    let seeded: Vec<String> = checked(
        sqlx::query_scalar(
            "SELECT builtin_key||' '||COALESCE(tenant_id,'-') FROM platform_iam.flare_iam_roles
             WHERE builtin_key IN ('sre','im_admin') ORDER BY 1",
        )
        .fetch_all(&mut *tx)
        .await,
        "CBR seeded readback",
    )?;
    checked(tx.rollback().await, "CBR host seed rollback")?;
    require(
        seeded == ["im_admin 19000001", "sre -"],
        "CBR003 host built-in roles not seeded",
    )?;
    pass("CBR003");

    // A key outside the catalog, or a key at another scope, is refused by the foreign key.
    let mut tx = checked(migrator.begin().await, "CBR refusal transaction")?;
    for (statement, id) in [
        (
            "INSERT INTO platform_iam.flare_iam_roles(scope_type,code,name,builtin_key) VALUES('platform','cbr-x','x','not_in_catalog')",
            "CBR004 unknown built-in key accepted",
        ),
        (
            "INSERT INTO platform_iam.flare_iam_roles(scope_type,tenant_id,code,name,builtin_key) VALUES('tenant','19000002','cbr-y','y','sre')",
            "CBR004 platform built-in key accepted at tenant scope",
        ),
        (
            "INSERT INTO platform_iam.flare_iam_roles(scope_type,code,name,builtin_key) VALUES('platform','cbr-z','z','im_admin')",
            "CBR004 tenant built-in key accepted at platform scope",
        ),
    ] {
        let mut probe = checked(sqlx::Acquire::begin(&mut *tx).await, "CBR savepoint")?;
        let result = sqlx::query(statement).execute(&mut *probe).await;
        checked(probe.rollback().await, "CBR savepoint rollback")?;
        require(sqlstate(result).as_deref() == Some("23503"), id)?;
    }
    checked(tx.rollback().await, "CBR refusal rollback")?;
    pass("CBR004");

    // Dropping a key still used by a role fails the sync; once unused it is removed.
    checked(
        sqlx::query("INSERT INTO platform_iam.flare_iam_roles(id,scope_type,code,name,builtin_key) VALUES('19000003','platform','cbr-sre','SRE','sre')")
            .execute(&migrator)
            .await,
        "CBR in-use fixture",
    )?;
    require(
        permission_catalog::sync(
            checked(migrator.acquire().await, "CBR acquire")?,
            &IAM.catalog,
        )
        .await
        .is_err()
            && keys(migrator.clone()).await?.len() == 8,
        "CBR005 a used built-in role was dropped",
    )?;
    checked(
        sqlx::query("DELETE FROM platform_iam.flare_iam_roles WHERE id='19000003'")
            .execute(&migrator)
            .await,
        "CBR in-use cleanup",
    )?;
    checked(
        permission_catalog::sync(
            checked(migrator.acquire().await, "CBR acquire")?,
            &IAM.catalog,
        )
        .await,
        "CBR005 template catalog sync failed",
    )?;
    require(
        keys(migrator.clone()).await? == template_rows
            && permission_catalog::validate(
                &mut *checked(migrator.acquire().await, "CBR acquire")?,
                &IAM.catalog,
            )
            .await
            .is_ok(),
        "CBR005 template built-in roles not restored",
    )?;
    pass("CBR005");
    migrator.close().await;
    Ok(())
}

/// The template catalog plus one platform code and one platform built-in role, as an upgrade
/// would ship them.
fn upgraded_catalog() -> flare_admin_iam::api::PermissionCatalog {
    let mut document: serde_json::Value =
        serde_json::from_str(flare_admin::bootstrap::wire::iam::PERMISSION_CATALOG).unwrap();
    document["permissions"].as_array_mut().unwrap().push(serde_json::json!(
        {"code":"admin:upgrade-probe","platform_only":false,"read_only":false,"surfaces":["platform"]}
    ));
    document["builtin_roles"].as_array_mut().unwrap().push(serde_json::json!(
        {"key":"platform_reviewer","name":"Reviewer","scope_type":"platform","restrict_to_pool":false,
         "allow":[{"kind":"exact","value":"admin:upgrade-probe"},{"kind":"exact","value":"admin:logs"}],
         "deny":[]}
    ));
    flare_admin_iam::api::PermissionCatalog::parse(document.to_string().leak()).unwrap()
}

/// An upgrade's catalog reaches a platform whose built-in roles were seeded: its new platform role
/// appears with every default, existing roles gain only the codes it adds, an administrator's
/// removal stays removed and no binding changes. An unseeded platform gets no roles from a sync.
async fn upgrade_extends_seeded_roles(admin_url: &str) -> Checked<()> {
    let migrator = checked(PgPool::connect(admin_url).await, "CUP migrator connect")?;
    let grants = |pool: PgPool, key: &'static str| async move {
        checked(
            sqlx::query_scalar::<_, String>(
                "SELECT p.code FROM platform_iam.flare_iam_role_permissions rp
                 JOIN platform_iam.flare_iam_permissions p ON p.id=rp.permission_id
                 JOIN platform_iam.flare_iam_roles r ON r.id=rp.role_id
                 WHERE r.scope_type='platform' AND r.builtin_key=$1 ORDER BY p.code COLLATE \"C\"",
            )
            .bind(key)
            .fetch_all(&pool)
            .await,
            "CUP grants readback",
        )
    };
    let bindings = |pool: PgPool| async move {
        checked(
            sqlx::query_scalar::<_, String>(
                "SELECT subject_id||' '||role_id||' '||scope_type||' '||scope_id
                 FROM platform_iam.role_bindings ORDER BY 1",
            )
            .fetch_all(&pool)
            .await,
            "CUP bindings readback",
        )
    };
    let platform_roles: i64 = checked(
        sqlx::query_scalar(
            "SELECT count(*) FROM platform_iam.flare_iam_roles WHERE scope_type='platform'",
        )
        .fetch_one(&migrator)
        .await,
        "CUP role count",
    )?;
    require(
        platform_roles == 0,
        "CUP001 a sync seeded an unseeded platform",
    )?;
    let mut tx = checked(migrator.begin().await, "CUP seed transaction")?;
    let mut fence = checked(
        flare_admin_iam::api::RoleBundleTransaction::lock(&mut tx).await,
        "CUP seed lock",
    )?;
    checked(
        flare_admin_iam::api::role_bindings::seed_new_defaults(&mut fence, &IAM.catalog).await,
        "CUP seed failed",
    )?;
    checked(tx.commit().await, "CUP seed commit")?;
    // A staff member holds the administrator role, and an administrator removed one of its codes.
    checked(
        sqlx::raw_sql(
            "INSERT INTO platform_iam.flare_iam_employees(id,tenant_id,username,password_hash)
               VALUES('19000101',NULL,'cup-staff-fixture','not-a-login');
             INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id)
               SELECT '19000101',id,'platform','' FROM platform_iam.flare_iam_roles
               WHERE scope_type='platform' AND builtin_key='platform_admin';
             DELETE FROM platform_iam.flare_iam_role_permissions rp
               USING platform_iam.flare_iam_roles r, platform_iam.flare_iam_permissions p
               WHERE r.id=rp.role_id AND p.id=rp.permission_id
                 AND r.builtin_key='platform_admin' AND p.code='admin:logs'",
        )
        .execute(&migrator)
        .await,
        "CUP fixture",
    )?;
    let administrator = grants(migrator.clone(), "platform_admin").await?;
    let officer = grants(migrator.clone(), "security_officer").await?;
    let bound = bindings(migrator.clone()).await?;
    require(
        !administrator.is_empty()
            && !administrator.iter().any(|code| code == "admin:logs")
            && bound.len() == 1,
        "CUP fixture state",
    )?;
    pass("CUP001");

    let upgraded = upgraded_catalog();
    for failure in [
        "CUP002 upgrade sync failed",
        "CUP002 replayed upgrade sync failed",
    ] {
        checked(
            permission_catalog::sync(checked(migrator.acquire().await, "CUP acquire")?, &upgraded)
                .await,
            failure,
        )?;
    }
    require(
        grants(migrator.clone(), "platform_reviewer").await?
            == ["admin:logs", "admin:upgrade-probe"],
        "CUP002 the new built-in role is missing or lacks its defaults",
    )?;
    let mut extended = administrator.clone();
    extended.push("admin:upgrade-probe".into());
    extended.sort();
    require(
        grants(migrator.clone(), "platform_admin").await? == extended,
        "CUP003 an existing role did not gain exactly the added code",
    )?;
    require(
        grants(migrator.clone(), "security_officer").await? == officer,
        "CUP003 a role gained a code its rule does not select",
    )?;
    require(
        bindings(migrator.clone()).await? == bound
            && permission_catalog::validate(
                &mut *checked(migrator.acquire().await, "CUP acquire")?,
                &upgraded,
            )
            .await
            .is_ok(),
        "CUP003 the upgrade changed bindings or left the directory invalid",
    )?;
    pass("CUP003");
    migrator.close().await;
    Ok(())
}

#[tokio::test]
#[ignore = "requires a fresh owned initialized DB with its migrate and runtime logins"]
async fn permission_catalog_real_pg() {
    if let Err(id) = run().await {
        panic!("{id}");
    }
}
