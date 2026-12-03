//! Explicitly opt-in integration with the already migrated, root-owned disposable context DB.
//! This is repository/query/domain evidence, not HTTP authorization or a production stack.
use flare_admin_audit::{
    application::handlers::{command::CommandHandler, query::QueryHandler},
    domain::events::{Event, EventActor},
    domain::read_repo::AuditFilter as Filter,
    domain::{Completion, Operation, TenantPurgeDisposition},
    infrastructure::{
        Postgres,
        postgres_write::events::{Filter as EvidenceFilter, Store},
        postgres_write::purge::purge_tenant,
    },
};
use flare_admin_kernel::{Error, TenantId};
use flare_admin_kernel::{
    InTx,
    resources::{NoResources, TenantResources},
};
use serde_json::{Value, json};
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{collections::BTreeSet, str::FromStr, sync::Arc, time::Duration};

fn fixed<T, E>(result: std::result::Result<T, E>, id: &str) -> T {
    match result {
        Ok(value) => value,
        Err(_) => panic!("{id}: fixture operation failed"),
    }
}
fn named(id: &str) {
    println!("{id} PASS");
}
fn operation(request: &str, tenant: Option<&str>, actor: &str, path: &str) -> Operation {
    Operation {
        request_id: request.into(),
        tenant_id: tenant.map(str::to_string),
        actor_id: Some("9011".into()),
        actor_name: actor.into(),
        method: "POST".into(),
        path: path.into(),
        ip: "198.51.100.7".into(),
    }
}
fn completion(request: &str, status: i32) -> Completion {
    Completion {
        request_id: request.into(),
        status,
        duration_ms: 42,
        actor_id: None,
        actor_name: None,
        tenant_id: None,
    }
}
fn filter(
    tenant: Option<&str>,
    keyword: Option<&str>,
    status: Option<i32>,
    page: Option<i64>,
    size: Option<i64>,
) -> Filter {
    Filter {
        tenant_id: tenant.map(str::to_string),
        keyword: keyword.map(str::to_string),
        status,
        page,
        page_size: size,
    }
}
fn ids(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .expect("fixture page items")
        .iter()
        .map(|row| {
            row["request_id"]
                .as_str()
                .expect("fixture request ID")
                .to_string()
        })
        .collect()
}
async fn snapshot(pool: &PgPool) -> Vec<Value> {
    fixed(
        sqlx::query_scalar(
            "SELECT to_jsonb(l) FROM platform_audit.operation_log_entries l ORDER BY request_id",
        )
        .fetch_all(pool)
        .await,
        "C7PG-snapshot",
    )
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires the explicitly owned migrated disposable audit PostgreSQL fixture"]
async fn audit_postgres_schema_scope_and_preserve_history() {
    fixed(
        tokio::time::timeout(Duration::from_secs(60), exercise()).await,
        "C7PG-deadline",
    );
}

async fn exercise() {
    let url = fixed(
        std::env::var("PLATFORM_CONTEXT_TEST_DATABASE_URL"),
        "C7PG-env",
    );
    let owner = fixed(
        std::env::var("PLATFORM_CONTEXT_TEST_OWNER"),
        "C7PG-owner-env",
    );
    let nonce = owner
        .strip_prefix("codex-r4-context:")
        .and_then(|s| s.strip_suffix(":c7"))
        .expect("C7PG-owner-format");
    assert!(
        (8..=32).contains(&nonce.len())
            && nonce
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "C7PG-owner-nonce"
    );
    let owned_database = format!("codex_context_c7_{nonce}");
    let options = fixed(PgConnectOptions::from_str(&url), "C7PG-url").options([
        ("search_path", "public"),
        ("statement_timeout", "2000"),
        ("lock_timeout", "250"),
    ]);
    assert_eq!(
        options.get_database(),
        Some(owned_database.as_str()),
        "C7PG-owned-database"
    );
    assert!(
        matches!(options.get_host(), "127.0.0.1" | "::1"),
        "C7PG-loopback-only"
    );
    assert!(options.get_socket().is_none(), "C7PG-no-socket-override");
    let expected_runtime = options.get_username().to_string();
    assert!(!expected_runtime.is_empty(), "C7PG-runtime-name");
    let migrator = fixed(
        std::env::var("PLATFORM_CONTEXT_TEST_DATABASE_OWNER"),
        "C7PG-migrator-env",
    );
    assert_ne!(migrator, expected_runtime, "C7PG-migrator-is-not-runtime");
    let owner_options = options.clone().username(&migrator);
    let pool = fixed(
        PgPoolOptions::new()
            .max_connections(2)
            .acquire_timeout(Duration::from_secs(3))
            .connect_with(options)
            .await,
        "C7PG-connect",
    );
    let identity: (String, String, Option<String>) = fixed(sqlx::query_as(
        "SELECT current_database()::text, current_user::text, shobj_description(oid,'pg_database') FROM pg_catalog.pg_database WHERE datname=current_database()")
        .fetch_one(&pool).await, "C7PG-identity");
    assert_eq!(identity.0, owned_database, "C7PG-owned-database");
    assert_eq!(identity.2.as_deref(), Some(owner.as_str()), "C7PG-comment");
    assert!(identity.1 == expected_runtime, "C7PG-runtime-identity");
    let database_owner: String = fixed(
        sqlx::query_scalar(
            "SELECT pg_get_userbyid(datdba)::text FROM pg_catalog.pg_database WHERE datname=current_database()",
        )
        .fetch_one(&pool)
        .await,
        "C7PG-database-owner",
    );
    assert_eq!(database_owner, migrator, "C7PG-database-owner");
    let privileges: (bool, bool, bool, bool, bool, bool, bool, bool) = fixed(sqlx::query_as(
        "SELECT rolcanlogin, rolsuper, rolcreatedb, rolcreaterole, pg_has_role(current_user,'platform_api','USAGE'), pg_has_role(current_user,'platform_worker','USAGE'), has_schema_privilege(current_user,'platform_audit','CREATE'), has_table_privilege(current_user,'platform_audit.flare_operation_logs','SELECT') AND has_table_privilege(current_user,'platform_audit.flare_operation_logs','INSERT') AND NOT has_table_privilege(current_user,'platform_audit.flare_operation_logs','UPDATE') AND NOT has_table_privilege(current_user,'platform_audit.flare_operation_logs','DELETE') AND NOT has_table_privilege(current_user,'platform_audit.flare_operation_logs','TRUNCATE') AND NOT has_table_privilege(current_user,'platform_audit.flare_operation_completions','UPDATE') AND NOT has_table_privilege(current_user,'platform_audit.flare_operation_completions','DELETE') FROM pg_catalog.pg_roles WHERE rolname=current_user")
        .fetch_one(&pool).await, "C7PG-runtime-privileges");
    assert_eq!(
        privileges,
        (true, false, false, false, true, true, false, true),
        "C7PG-runtime-append-only-not-migrator"
    );
    let search_path: String = fixed(
        sqlx::query_scalar("SHOW search_path")
            .fetch_one(&pool)
            .await,
        "C7PG-search-path",
    );
    assert_eq!(search_path, "public", "C7PG-no-bridge");
    let relations: (bool, bool) = fixed(sqlx::query_as(
        "SELECT pg_catalog.to_regclass('public.flare_operation_logs') IS NULL, pg_catalog.to_regclass('platform_audit.flare_operation_logs') IS NOT NULL")
        .fetch_one(&pool).await, "C7PG-relations");
    assert_eq!(relations, (true, true), "C7PG-no-shadow-table");
    let table_owner: String = fixed(sqlx::query_scalar("SELECT pg_catalog.pg_get_userbyid(c.relowner)::text FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname='platform_audit' AND c.relname='flare_operation_logs' AND c.relkind='r'")
        .fetch_one(&pool).await, "C7PG-table-owner");
    assert_eq!(table_owner, "platform_audit_owner", "C7PG-owned-relation");
    let foreign_keys: i64 = fixed(sqlx::query_scalar("SELECT count(*) FROM pg_catalog.pg_constraint WHERE contype='f' AND conrelid='platform_audit.flare_operation_logs'::regclass")
        .fetch_one(&pool).await, "C7PG-table-foreign-keys");
    assert_eq!(foreign_keys, 0, "C7PG-history-has-no-cascade-FK");
    let mut connection = fixed(pool.acquire().await, "C7PG-connection");
    let initial = fixed(
        flare_admin_kernel::persistence::initial_schema::digest(&mut connection).await,
        "C7PG-initial-model",
    );
    assert!(initial.is_some(), "C7PG-initial-model");
    drop(connection);
    assert!(snapshot(&pool).await.is_empty(), "C7PG-fresh-audit-table");
    named("C7PG001");

    let repo = Postgres { pool: pool.clone() };
    let commands = CommandHandler(repo.clone());
    let queries = QueryHandler(repo);
    for (request, tenant, actor, path) in [
        ("c7pg-tenant-a", None, "fixture actor a", "/fixture/a"),
        (
            "c7pg-tenant-a-pending",
            Some("2101"),
            "fixture actor pending",
            "/fixture/pending",
        ),
        (
            "c7pg-tenant-b",
            Some("2102"),
            "fixture actor b",
            "/fixture/b",
        ),
        (
            "c7pg-platform",
            None,
            "fixture platform actor",
            "/fixture/platform",
        ),
    ] {
        fixed(
            commands
                .reserve(operation(request, tenant, actor, path))
                .await,
            "C7PG-reserve",
        );
    }
    let pending = snapshot(&pool).await;
    assert_eq!(pending.len(), 4, "C7PG-reserve-count");
    assert!(
        pending
            .iter()
            .all(|row| row["status"] == 0 && row["duration_ms"] == 0),
        "C7PG-reserve-pending"
    );
    assert!(
        pending.iter().all(|row| row["id"]
            .as_str()
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))),
        "C7PG-string-identifiers"
    );
    assert!(
        pending
            .iter()
            .find(|row| row["request_id"] == "c7pg-tenant-a")
            .expect("fixture attribution pending row")["tenant_id"]
            .is_null(),
        "C7PG-attribution-starts-null"
    );
    named("C7PG002");

    let duplicate = commands
        .reserve(operation(
            "c7pg-tenant-a",
            Some("2102"),
            "different actor",
            "/different",
        ))
        .await;
    match duplicate {
        Err(Error::Conflict(message)) => {
            assert_eq!(message, "error.record.duplicate", "C7PG-duplicate-error")
        }
        _ => panic!("C7PG-duplicate: expected existing Conflict"),
    }
    assert_eq!(snapshot(&pool).await, pending, "C7PG-duplicate-no-effect");
    named("C7PG003");

    let mut completed = completion("c7pg-tenant-a", 201);
    completed.actor_id = Some("9012".into());
    completed.actor_name = Some("updated fixture actor".into());
    completed.tenant_id = Some("2101".into());
    fixed(commands.complete(completed).await, "C7PG-complete-a");
    fixed(
        commands.complete(completion("c7pg-tenant-b", 403)).await,
        "C7PG-complete-b",
    );
    fixed(
        commands.complete(completion("c7pg-platform", 200)).await,
        "C7PG-complete-platform",
    );
    let before_conflict = snapshot(&pool).await;
    assert_eq!(
        before_conflict
            .iter()
            .find(|row| row["request_id"] == "c7pg-tenant-a")
            .expect("fixture attribution completed row")["tenant_id"],
        "2101",
        "C7PG-completion-target-attribution"
    );
    for request in ["c7pg-tenant-a", "c7pg-missing"] {
        match commands.complete(completion(request, 500)).await {
            Err(Error::Conflict(message)) => {
                assert_eq!(message, "error.audit.complete", "C7PG-complete-conflict")
            }
            _ => panic!("C7PG-complete-conflict: expected existing Conflict"),
        }
    }
    assert_eq!(
        snapshot(&pool).await,
        before_conflict,
        "C7PG-conflict-no-effect"
    );
    named("C7PG004");

    let invalid = commands
        .complete(completion("c7pg-tenant-a-pending", 0))
        .await;
    assert!(
        matches!(invalid, Err(Error::Validation(_))),
        "C7PG-invalid-completion"
    );
    let invalid = commands
        .reserve(operation(
            "",
            Some("2101"),
            "fixture invalid actor",
            "/fixture/invalid",
        ))
        .await;
    assert!(
        matches!(invalid, Err(Error::Validation(_))),
        "C7PG-invalid-operation"
    );
    assert_eq!(
        snapshot(&pool).await,
        before_conflict,
        "C7PG-validation-no-effect"
    );
    named("C7PG005");

    // The history is append-only for runtime logins: a direct rewrite is refused.
    let rewrite = sqlx::query(
        "UPDATE platform_audit.flare_operation_logs SET created_at=$1 WHERE request_id LIKE $2",
    )
    .bind(1_700_000_000_000_i64)
    .bind("c7pg-%")
    .execute(&pool)
    .await;
    assert!(
        rewrite
            .as_ref()
            .err()
            .and_then(|error| error.as_database_error())
            .and_then(|error| error.code())
            .is_some_and(|code| code == "42501"),
        "C7PG-runtime-update-denied"
    );
    assert_eq!(
        snapshot(&pool).await,
        before_conflict,
        "C7PG-denied-update-no-effect"
    );
    // Only the context owner may pin the timestamps that make the order fixture exact.
    let owner_pool = fixed(
        PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(3))
            .connect_with(owner_options)
            .await,
        "C7PG-owner-connect",
    );
    fixed(
        sqlx::query(
            "UPDATE platform_audit.flare_operation_logs SET created_at=$1 WHERE request_id LIKE $2",
        )
        .bind(1_700_000_000_000_i64)
        .bind("c7pg-%")
        .execute(&owner_pool)
        .await,
        "C7PG-fixed-order-fixture",
    );
    owner_pool.close().await;
    let all = fixed(
        queries
            .list(
                None,
                filter(Some("*"), Some("c7pg-"), None, Some(0), Some(200)),
            )
            .await,
        "C7PG-list-all",
    );
    assert_eq!(
        (
            all["total"].as_i64(),
            all["page"].as_i64(),
            all["page_size"].as_i64()
        ),
        (Some(4), Some(1), Some(100)),
        "C7PG-page-clamps"
    );
    let expected_fields: BTreeSet<&str> = [
        "id",
        "request_id",
        "tenant_id",
        "actor_id",
        "actor_name",
        "method",
        "path",
        "ip",
        "status",
        "duration_ms",
        "created_at",
    ]
    .into_iter()
    .collect();
    let rows = all["items"].as_array().expect("fixture all items");
    for row in rows {
        assert_eq!(
            row.as_object()
                .expect("fixture log object")
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            expected_fields,
            "C7PG-exact-eleven-columns"
        );
    }
    let a = rows
        .iter()
        .find(|row| row["request_id"] == "c7pg-tenant-a")
        .expect("fixture completed a");
    assert_eq!(
        a,
        &json!({"id":a["id"], "request_id":"c7pg-tenant-a", "tenant_id":"2101", "actor_id":"9012", "actor_name":"updated fixture actor", "method":"POST", "path":"/fixture/a", "ip":"198.51.100.7", "status":201, "duration_ms":42, "created_at":1_700_000_000_000_i64}),
        "C7PG-full-completed-row"
    );
    let b = rows
        .iter()
        .find(|row| row["request_id"] == "c7pg-tenant-b")
        .expect("fixture completed b");
    assert_eq!(
        (
            b["tenant_id"].as_str(),
            b["actor_id"].as_str(),
            b["actor_name"].as_str()
        ),
        (Some("2102"), Some("9011"), Some("fixture actor b")),
        "C7PG-coalesce-preserves-existing"
    );
    let p = rows
        .iter()
        .find(|row| row["request_id"] == "c7pg-platform")
        .expect("fixture platform row");
    assert!(p["tenant_id"].is_null(), "C7PG-null-platform-tenant");
    let pending_row = rows
        .iter()
        .find(|row| row["request_id"] == "c7pg-tenant-a-pending")
        .expect("fixture pending a");
    assert_eq!(
        (
            pending_row["status"].as_i64(),
            pending_row["duration_ms"].as_i64()
        ),
        (Some(0), Some(0)),
        "C7PG-pending-remains-visible"
    );
    named("C7PG006");

    let a_page = fixed(
        queries
            .list(
                Some("2101"),
                filter(Some("*"), Some("c7pg-"), None, None, None),
            )
            .await,
        "C7PG-actor-scope-all",
    );
    assert_eq!(a_page["total"], 2, "C7PG-actor-cannot-widen-all");
    assert!(
        a_page["items"]
            .as_array()
            .expect("fixture tenant items")
            .iter()
            .all(|row| row["tenant_id"] == "2101"),
        "C7PG-actor-own-tenant-only"
    );
    let a_other = fixed(
        queries
            .list(
                Some("2101"),
                filter(Some("2102"), Some("c7pg-"), None, None, None),
            )
            .await,
        "C7PG-actor-scope-other",
    );
    assert_eq!(
        ids(&a_other),
        ids(&a_page),
        "C7PG-actor-ignores-other-request"
    );
    let platform_page = fixed(
        queries
            .list(None, filter(None, Some("c7pg-"), None, None, None))
            .await,
        "C7PG-null-scope",
    );
    assert_eq!(
        ids(&platform_page),
        ["c7pg-platform"],
        "C7PG-null-scope-is-not-all"
    );
    let b_page = fixed(
        queries
            .list(
                None,
                filter(Some(" 2102 "), Some("c7pg-"), None, None, None),
            )
            .await,
        "C7PG-platform-explicit-tenant",
    );
    assert_eq!(
        ids(&b_page),
        ["c7pg-tenant-b"],
        "C7PG-explicit-trimmed-tenant"
    );
    named("C7PG007");

    for (keyword, expected) in [
        ("updated fixture actor", "c7pg-tenant-a"),
        ("/fixture/b", "c7pg-tenant-b"),
        ("c7pg-platform", "c7pg-platform"),
    ] {
        let page = fixed(
            queries
                .list(None, filter(Some("*"), Some(keyword), None, None, None))
                .await,
            "C7PG-keyword-fields",
        );
        assert_eq!(ids(&page), [expected], "C7PG-keyword-result");
    }
    let status_page = fixed(
        queries
            .list(
                None,
                filter(Some("*"), Some("c7pg-"), Some(403), None, None),
            )
            .await,
        "C7PG-status-filter",
    );
    assert_eq!(ids(&status_page), ["c7pg-tenant-b"], "C7PG-status-result");
    let empty = fixed(
        queries
            .list(
                None,
                filter(Some("*"), Some("c7pg-no-match"), None, None, None),
            )
            .await,
        "C7PG-empty-filter",
    );
    assert_eq!(empty["total"], 0, "C7PG-empty-count");
    assert!(ids(&empty).is_empty(), "C7PG-empty-items");
    named("C7PG008");

    let actual_ids: Vec<&str> = rows
        .iter()
        .map(|row| row["id"].as_str().expect("fixture string ID"))
        .collect();
    let mut expected_order = actual_ids.clone();
    expected_order.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(actual_ids, expected_order, "C7PG-created-tie-id-desc");
    let first = fixed(
        queries
            .list(
                None,
                filter(Some("*"), Some("c7pg-"), None, Some(1), Some(1)),
            )
            .await,
        "C7PG-first-page",
    );
    let second = fixed(
        queries
            .list(
                None,
                filter(Some("*"), Some("c7pg-"), None, Some(2), Some(1)),
            )
            .await,
        "C7PG-second-page",
    );
    assert_eq!(
        (&first["items"][0], &second["items"][0]),
        (&rows[0], &rows[1]),
        "C7PG-offset-order"
    );
    named("C7PG009");

    let before_purge = snapshot(&pool).await;
    let tenant = fixed(TenantId::new("2101"), "C7PG-validated-tenant");
    let mut tx = fixed(pool.begin().await, "C7PG-begin-rollback");
    fixed(
        sqlx::query(
            "INSERT INTO platform_audit.flare_operation_logs(request_id,tenant_id,actor_id,actor_name,method,path,ip,status,duration_ms) VALUES($1,'2101','9011','fixture caller','POST','/fixture/caller','198.51.100.7',0,0)",
        )
        .bind("c7pg-caller-write")
        .execute(&mut *tx)
        .await,
        "C7PG-caller-write",
    );
    let before_local: Vec<Value> = fixed(
        sqlx::query_scalar(
            "SELECT to_jsonb(l) FROM platform_audit.operation_log_entries l ORDER BY request_id",
        )
        .fetch_all(&mut *tx)
        .await,
        "C7PG-before-local",
    );
    assert_ne!(before_local, before_purge, "C7PG-caller-write-is-real");
    assert_eq!(
        fixed(
            purge_tenant(&mut tx, &tenant).await,
            "C7PG-preserve-disposition"
        ),
        TenantPurgeDisposition::PreserveHistory,
        "C7PG-typed-policy"
    );
    let after_local: Vec<Value> = fixed(
        sqlx::query_scalar(
            "SELECT to_jsonb(l) FROM platform_audit.operation_log_entries l ORDER BY request_id",
        )
        .fetch_all(&mut *tx)
        .await,
        "C7PG-after-local",
    );
    assert_eq!(after_local, before_local, "C7PG-no-rows-or-fields-removed");
    fixed(tx.rollback().await, "C7PG-rollback");
    assert_eq!(
        snapshot(&pool).await,
        before_purge,
        "C7PG-caller-rollback-still-controls-transaction"
    );
    named("C7PG010");

    let mut tx = fixed(pool.begin().await, "C7PG-begin-commit");
    assert_eq!(
        fixed(purge_tenant(&mut tx, &tenant).await, "C7PG-preserve-again"),
        TenantPurgeDisposition::PreserveHistory,
        "C7PG-repeat-policy"
    );
    fixed(tx.commit().await, "C7PG-caller-commit");
    assert_eq!(
        snapshot(&pool).await,
        before_purge,
        "C7PG-retained-history-after-commit"
    );
    named("C7PG011");
    pool.close().await;
}

/// A nonce database on the owned local endpoint, holding the platform roles and the initial
/// schema; dropped afterwards whatever the outcome.
#[tokio::test(flavor = "current_thread")]
#[ignore = "requires explicitly owned local PG fixture endpoint"]
async fn requests_filter_by_time_action_outcome_and_keyword() {
    let options: PgConnectOptions = std::env::var("FLARE_FUNCTIONAL_PG_ADMIN_URL")
        .expect("owned PG URL")
        .parse()
        .expect("owned PG URL format");
    assert!(matches!(
        options.get_host(),
        "127.0.0.1" | "localhost" | "::1"
    ));
    assert_eq!(options.get_database(), Some("postgres"));
    let admin = fixed(
        PgPoolOptions::new()
            .max_connections(1)
            .connect_with(options.clone())
            .await,
        "FILTER-admin",
    );
    let db = format!("flare_audit_filter_{}", uuid::Uuid::new_v4().simple());
    fixed(
        sqlx::query(&format!("CREATE DATABASE {db}"))
            .execute(&admin)
            .await,
        "FILTER-create-database",
    );
    let pool = fixed(
        PgPoolOptions::new()
            .max_connections(2)
            .connect_with(options.database(&db))
            .await,
        "FILTER-connect",
    );
    // A local task: the panic still comes back as a join error so the database is dropped,
    // without asking the sqlx futures to be `Send`.
    let outcome = tokio::task::LocalSet::new()
        .run_until(async {
            tokio::task::spawn_local(tokio::time::timeout(
                Duration::from_secs(60),
                filter_requests(pool.clone()),
            ))
            .await
        })
        .await;
    pool.close().await;
    fixed(
        sqlx::query(&format!("DROP DATABASE {db} WITH (FORCE)"))
            .execute(&admin)
            .await,
        "FILTER-drop-database",
    );
    admin.close().await;
    match outcome {
        Ok(finished) => fixed(finished, "FILTER-deadline"),
        Err(failure) => std::panic::resume_unwind(failure.into_panic()),
    }
}

const FILTER_TENANT: &str = "990001";

async fn filter_requests(pool: PgPool) {
    fixed(
        sqlx::raw_sql(include_str!("../../../server/resources/db-roles.sql"))
            .execute(&pool)
            .await,
        "FILTER-roles",
    );
    let mut tx = fixed(pool.begin().await, "FILTER-schema-begin");
    // Audit's own model on the kernel's shared helpers is enough: contexts compose by parts.
    let model = [
        "SET LOCAL search_path = pg_catalog,public;\nSET LOCAL check_function_bodies = false;\n",
        flare_admin_kernel::api::SCHEMA,
        flare_admin_audit::api::SCHEMA,
    ]
    .concat();
    fixed(
        sqlx::raw_sql(&model).execute(&mut *tx).await,
        "FILTER-schema",
    );
    fixed(tx.commit().await, "FILTER-schema-commit");
    let store = Store::new(pool.clone(), Arc::new(NoResources));
    let request =
        |id: &str, at_ms: i64, method: &str, path: &str, reason: Option<&str>| Event::Request {
            request_id: id.into(),
            at_ms,
            scope: "platform".into(),
            method: method.into(),
            path: path.into(),
            permission: None,
            actor: Some(EventActor {
                id: "9801".into(),
                tenant_id: Some(FILTER_TENANT.into()),
                credential: "session".into(),
            }),
            client_ip: "127.0.0.1".into(),
            idempotency_key: None,
            reason: reason.map(str::to_owned),
        };
    let result = |id: &str, at_ms: i64, status: u16| Event::Result {
        request_id: id.into(),
        at_ms,
        scope: "platform".into(),
        status,
        duration_ms: 5,
        replayed: false,
    };
    for event in [
        // 1000: a creation that committed an effect whose reason is stated.
        request("filter-create", 1000, "POST", "/api/v1/admin/tenants", None),
        Event::Effect {
            request_id: "filter-create".into(),
            at_ms: 1000,
            scope: "platform".into(),
            source: "platform".into(),
            actor_id: "9801".into(),
            actor_type: "staff".into(),
            credential_id: None,
            permission: None,
            aggregate: "tenant".into(),
            aggregate_id: "990002".into(),
            action: "created".into(),
            outcome: "committed".into(),
            reason: Some("违规".into()),
        },
        result("filter-create", 1000, 200),
        // 2000: a refused deletion whose reason is in the request evidence only.
        request(
            "filter-delete",
            2000,
            "DELETE",
            "/api/v1/admin/plans/basic",
            Some("清理"),
        ),
        result("filter-delete", 2000, 404),
        // 3000: an update still waiting for its result.
        request(
            "filter-update",
            3000,
            "PUT",
            "/api/v1/admin/apps/1/runtime",
            None,
        ),
        // 4000: a worker run, which has no HTTP method.
        Event::JobFinished {
            request_id: "job:filter-run".into(),
            at_ms: 4000,
            scope: "platform".into(),
            job_id: "filter-job".into(),
            run_id: "filter-run".into(),
            handler: "system.heartbeat".into(),
            tenant_id: Some(FILTER_TENANT.into()),
            outcome: "success".into(),
        },
    ] {
        assert!(fixed(store.ingest(&event).await, "FILTER-ingest"));
    }
    assert_eq!(
        fixed(
            listed(&store, window(Some(1500), None)).await,
            "FILTER-from"
        ),
        ["job:filter-run", "filter-update", "filter-delete"]
    );
    assert_eq!(
        fixed(
            listed(&store, window(Some(1500), Some(2500))).await,
            "FILTER-range"
        ),
        ["filter-delete"]
    );
    for (action, expected) in [
        ("delete", "filter-delete"),
        ("create", "filter-create"),
        ("update", "filter-update"),
    ] {
        let found = listed(
            &store,
            EvidenceFilter {
                action: Some(action.into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(fixed(found, "FILTER-action"), [expected], "{action}");
    }
    for (outcome, expected) in [
        ("failed", vec!["filter-delete"]),
        ("unconfirmed", vec!["filter-update"]),
        ("succeeded", vec!["job:filter-run", "filter-create"]),
    ] {
        let found = listed(
            &store,
            EvidenceFilter {
                outcome: Some(outcome.into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(fixed(found, "FILTER-outcome"), expected, "{outcome}");
    }
    for (keyword, expected) in [
        ("TENANTS", vec!["filter-create"]),
        ("违规", vec!["filter-create"]),
        ("清理", vec!["filter-delete"]),
        ("%", vec![]),
    ] {
        let found = listed(
            &store,
            EvidenceFilter {
                keyword: Some(keyword.into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(fixed(found, "FILTER-keyword"), expected, "{keyword}");
    }
    for refused in [
        EvidenceFilter {
            action: Some("drop".into()),
            ..Default::default()
        },
        window(Some(5), Some(1)),
    ] {
        match listed(&store, refused).await {
            Err(Error::Validation(message)) => assert_eq!(message, "invalid audit filter"),
            _ => panic!("FILTER-refused: expected the invalid filter error"),
        }
    }
    resource_scoped_events(&pool, &store).await;
    recorded_changes(&pool).await;
    savepoint_changes(&pool).await;
    named("FILTER001");
}

/// `record_change` writes access-change evidence in the caller's transaction: a worker change
/// stands alone, a staff change joins its request, a resource change lands under its owner, and
/// an action outside the recording context is refused before anything is written.
async fn recorded_changes(pool: &PgPool) {
    use flare_admin_audit::infrastructure::postgres_write::{
        events::ResourceScope,
        transaction::{Change, WriteContext, record, record_change},
    };
    static OWNERS: OneResource = OneResource;
    let scoped = |id: &'static str| ResourceScope {
        id,
        owners: &OWNERS,
    };
    let change = |action: &'static str, resource: Option<ResourceScope<'static>>| Change {
        action,
        aggregate: "change_set",
        aggregate_id: "cs-1",
        reason: Some("rotate"),
        summary: "items=2",
        affected: 2,
        resource,
    };
    let staff = || WriteContext {
        request_id: "chg-refused".into(),
        actor_id: "9801".into(),
        actor_tenant: None,
        permission: None,
        reason: None,
    };
    let mut outer = fixed(pool.begin().await, "CHG-begin");
    let mut tx = InTx::of(&mut outer);
    fixed(
        record_change(&mut tx, change("signing.rotated", None), "signing").await,
        "CHG-worker",
    );
    fixed(
        WriteContext {
            request_id: "chg-request".into(),
            actor_id: "9801".into(),
            actor_tenant: None,
            permission: Some("platform:signing:rotate".into()),
            reason: None,
        }
        .run(record_change(
            &mut tx,
            change("signing.published", Some(scoped("res-1"))),
            "signing",
        ))
        .await,
        "CHG-staff",
    );
    assert!(
        record_change(&mut tx, change("release.published", None), "signing")
            .await
            .is_err()
    );
    // The owner comes from the port: an unknown resource, or a writer acting in another
    // tenant than the resource's owner, is refused.
    assert!(
        record_change(
            &mut tx,
            change("signing.published", Some(scoped("res-2"))),
            "signing"
        )
        .await
        .is_err()
    );
    for stated in [Some("990999"), None] {
        let refused = staff()
            .run(record(
                &mut tx,
                "9801",
                stated,
                Some(scoped("res-1")),
                "change_set",
                "cs-2",
                "updated",
            ))
            .await;
        assert!(
            matches!(refused, Err(Error::Validation(ref m)) if m == "audit effect resource ownership mismatch"),
            "{stated:?}"
        );
    }
    fixed(outer.commit().await, "CHG-commit");
    let rows: Vec<(String, Option<String>, Option<String>, Value)> = fixed(
        sqlx::query_as(
            "SELECT request_id,tenant_id::text,resource_id::text,payload FROM platform_audit.management_events
             WHERE payload->>'event'='flare.audit.access_change.v1' ORDER BY request_id",
        )
        .fetch_all(pool)
        .await,
        "CHG-rows",
    );
    assert_eq!(rows.len(), 2, "{rows:?}");
    let (staff, worker) = (&rows[0], &rows[1]);
    assert_eq!(staff.0, "chg-request");
    assert_eq!(
        (staff.1.as_deref(), staff.2.as_deref()),
        (Some(FILTER_TENANT), Some("res-1"))
    );
    assert_eq!(staff.3["actor_id"], "9801");
    assert_eq!(staff.3["affected"], 2);
    assert!(worker.0.starts_with("signing:cs-1:signing.rotated:"));
    assert_eq!((worker.1.as_deref(), worker.2.as_deref()), (None, None));
    assert_eq!(worker.3["actor_id"], "system:signing-worker");
    named("CHG001");
}

/// `record_change` inside a savepoint: the record joins the outer transaction when the
/// savepoint is released, and goes with the savepoint when it is rolled back.
async fn savepoint_changes(pool: &PgPool) {
    use flare_admin_audit::infrastructure::postgres_write::{
        events::ResourceScope,
        transaction::{Change, record_change},
    };
    static OWNERS: OneResource = OneResource;
    let change = |aggregate_id: &'static str| Change {
        action: "signing.rotated",
        aggregate: "change_set",
        aggregate_id,
        reason: None,
        summary: "items=1",
        affected: 1,
        resource: Some(ResourceScope {
            id: "res-1",
            owners: &OWNERS,
        }),
    };
    let count = |aggregate_id: &'static str| async move {
        let n: i64 = fixed(
            sqlx::query_scalar(
                "SELECT count(*) FROM platform_audit.management_events
                 WHERE payload->>'event'='flare.audit.access_change.v1'
                   AND payload->>'aggregate_id'=$1 AND tenant_id::text=$2",
            )
            .bind(aggregate_id)
            .bind(FILTER_TENANT)
            .fetch_one(pool)
            .await,
            "SAVEPOINT-count",
        );
        n
    };
    for (aggregate_id, release) in [("cs-kept", true), ("cs-dropped", false)] {
        let mut outer = fixed(pool.begin().await, "SAVEPOINT-begin");
        let mut savepoint = fixed(sqlx::Acquire::begin(&mut outer).await, "SAVEPOINT-open");
        fixed(
            record_change(
                &mut InTx::of(&mut savepoint),
                change(aggregate_id),
                "signing",
            )
            .await,
            "SAVEPOINT-record",
        );
        if release {
            fixed(savepoint.commit().await, "SAVEPOINT-release");
        } else {
            fixed(savepoint.rollback().await, "SAVEPOINT-rollback");
        }
        fixed(outer.commit().await, "SAVEPOINT-commit");
        assert_eq!(
            count(aggregate_id).await,
            i64::from(release),
            "{aggregate_id}"
        );
    }
    named("CHG002");
}

/// The host owns one resource, `res-1`, under the fixture tenant.
struct OneResource;
#[async_trait::async_trait]
impl TenantResources for OneResource {
    async fn owned_by(
        &self,
        _tx: &mut InTx<'_>,
        tenant: &str,
    ) -> flare_admin_kernel::Result<Vec<String>> {
        Ok(if tenant == FILTER_TENANT {
            vec!["res-1".into()]
        } else {
            Vec::new()
        })
    }
    async fn owner(
        &self,
        tx: &mut InTx<'_>,
        resource: &str,
    ) -> flare_admin_kernel::Result<Option<String>> {
        // Read through the caller's transaction, as a real adapter does.
        let one: i32 = sqlx::query_scalar("SELECT 1")
            .fetch_one(tx.connection())
            .await
            .map_err(|_| Error::Unavailable)?;
        Ok((one == 1 && resource == "res-1").then(|| FILTER_TENANT.into()))
    }
}

/// A resource-scoped event lands under the owning tenant with its resource id; an unknown
/// resource, or any resource without a host port, is refused.
async fn resource_scoped_events(pool: &PgPool, platform_only: &Store) {
    let scoped = |id: &str, scope: &str| Event::Result {
        request_id: id.into(),
        at_ms: 5000,
        scope: scope.into(),
        status: 200,
        duration_ms: 1,
        replayed: false,
    };
    let owned = Store::new(pool.clone(), Arc::new(OneResource));
    assert!(fixed(
        owned.ingest(&scoped("res-known", "res-1")).await,
        "RES-ingest"
    ));
    let (tenant, resource): (Option<String>, Option<String>) = fixed(
        sqlx::query_as(
            "SELECT tenant_id::text,resource_id::text FROM platform_audit.management_requests WHERE request_id='res-known'",
        )
        .fetch_one(pool)
        .await,
        "RES-row",
    );
    assert_eq!(
        (tenant.as_deref(), resource.as_deref()),
        (Some(FILTER_TENANT), Some("res-1"))
    );
    assert_eq!(
        fixed(
            listed(
                &owned,
                EvidenceFilter {
                    resource_id: Some("res-1".into()),
                    ..Default::default()
                }
            )
            .await,
            "RES-filter"
        ),
        ["res-known"]
    );
    assert!(owned.ingest(&scoped("res-unknown", "res-2")).await.is_err());
    assert!(
        platform_only
            .ingest(&scoped("res-none", "res-1"))
            .await
            .is_err()
    );
    named("RES001");
}

/// One page of the fixture tenant's correlated requests, by request ID; its total is the
/// number of rows it lists.
async fn listed(store: &Store, filter: EvidenceFilter) -> flare_admin_kernel::Result<Vec<String>> {
    let page = store
        .requests(
            None,
            EvidenceFilter {
                tenant_id: Some(FILTER_TENANT.into()),
                page_size: Some(100),
                ..filter
            },
        )
        .await?;
    let found = ids(&page);
    assert_eq!(
        page["total"].as_u64(),
        Some(found.len() as u64),
        "the count reads the rows the page lists"
    );
    Ok(found)
}

fn window(from_ms: Option<i64>, to_ms: Option<i64>) -> EvidenceFilter {
    EvidenceFilter {
        from_ms,
        to_ms,
        ..Default::default()
    }
}
