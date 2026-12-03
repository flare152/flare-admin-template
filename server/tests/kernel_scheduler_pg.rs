//! One opt-in initial-model Kernel/Catalog component method, 22 internal groups.
//! Requires the separately reviewed parent-fence production candidate; no copied
//! production writes, DDL, constraints removal, fallback DB or service startup.
use async_trait::async_trait;
use flare_admin_kernel::api::{
    Error, InTx, TenantId,
    persistence::purge::purge_tenant,
    scheduler::{
        application::{ExecutionRepository, JobRepository, Registry, TaskHandler},
        domain::{Claim, Input, Job, JobOwner, JobScope, Outcome},
        infrastructure::{
            Postgres as Repository, tenant_parent::TenantParentFence, verify_registered,
        },
    },
};
use flare_admin_tenancy::api::{job_parent, job_parent::JobParentError};
use serde_json::{Value, json};
use sqlx::{
    PgPool, Postgres, Transaction,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{
    str::FromStr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;

fn db<T>(result: Result<T, sqlx::Error>) -> T {
    match result {
        Ok(value) => value,
        Err(_) => panic!("KJPG database operation failed (details withheld)"),
    }
}
fn ok<T>(result: flare_admin_kernel::api::Result<T>) -> T {
    match result {
        Ok(value) => value,
        Err(_) => panic!("KJPG production operation failed (details withheld)"),
    }
}
fn map_parent(error: JobParentError) -> Error {
    match error {
        JobParentError::NotReadCommitted => {
            Error::Validation("任务写入事务必须使用 READ COMMITTED".into())
        }
        JobParentError::Unavailable => Error::Unavailable,
    }
}
fn mark(number: u8) {
    println!("KJPG{number:03} PASS");
}
fn job(name: &str, global: bool) -> Job {
    ok(Job::new(Input {
        name: name.into(),
        handler: if global {
            "system.heartbeat"
        } else {
            "dictionary.statistics"
        }
        .into(),
        cron: "0 * * * * *".into(),
        enabled: false,
        params: json!({"fixture":"KJPG"}),
    }))
}
struct Stub(&'static str, JobScope);
#[async_trait]
impl TaskHandler for Stub {
    fn code(&self) -> &'static str {
        self.0
    }
    fn label(&self) -> &'static str {
        self.0
    }
    fn scope(&self) -> JobScope {
        self.1
    }
    async fn execute(&self, _claim: &Claim) -> flare_admin_kernel::api::Result<Value> {
        Ok(json!({}))
    }
}

/// The startup check: the registry and the handler rows must agree in both directions, with the
/// matching scope, and a mismatch names the handler.
async fn registry_verified(pool: &PgPool) {
    let verify = |extra: Option<Stub>, tenant_scope: JobScope| {
        let pool = pool.clone();
        async move {
            let mut registry = Registry::default();
            for code in ["system.heartbeat", "role_bundle_publish", "iam_retention"] {
                ok(registry.register(Stub(code, JobScope::Platform)));
            }
            ok(registry.register(Stub("dictionary.statistics", tenant_scope)));
            if let Some(stub) = extra {
                ok(registry.register(stub));
            }
            let mut conn = db(pool.acquire().await);
            verify_registered(&mut conn, &registry).await
        }
    };
    assert!(
        verify(None, JobScope::Tenant).await.is_ok(),
        "KJPG matching registry"
    );
    match verify(
        Some(Stub("kjpg.unseeded", JobScope::Platform)),
        JobScope::Tenant,
    )
    .await
    {
        Err(Error::Validation(message)) => assert!(
            message.contains("without a row: [kjpg.unseeded (platform)]"),
            "{message}"
        ),
        _ => panic!("KJPG a handler without its row must fail"),
    }
    match verify(None, JobScope::Platform).await {
        Err(Error::Validation(message)) => assert!(
            message.contains("without a row: [dictionary.statistics (platform)]")
                && message.contains("registered handler: [dictionary.statistics (tenant)]"),
            "{message}"
        ),
        _ => panic!("KJPG a handler of the wrong scope must fail"),
    }
}

/// A job names a handler registered for its own scope: an unregistered handler, a platform-only
/// handler on a tenant job and a tenant-only handler on a platform job are refused by the
/// database. `dictionary.statistics` is the fixture's tenant handler.
async fn handlers_registered(pool: &PgPool) {
    let registered: Vec<(String, bool)> = db(sqlx::query_as(
        "SELECT handler::text,platform FROM platform_kernel.job_handlers ORDER BY 1",
    )
    .fetch_all(pool)
    .await);
    assert!(
        registered.contains(&("dictionary.statistics".into(), false))
            && registered.contains(&("system.heartbeat".into(), true)),
        "KJPG requires the fixture's tenant handler"
    );
    for (owner, handler) in [
        ("*", "kjpg.unregistered"),
        ("1", "kjpg.unregistered"),
        ("1", "system.heartbeat"),
        ("*", "dictionary.statistics"),
    ] {
        let mut tx = db(pool.begin().await);
        let refused = sqlx::query("INSERT INTO platform_kernel.flare_jobs(tenant_id,name,handler,cron,next_run_at) VALUES($1,'kjpg-refused',$2,'0 * * * * *',0)")
            .bind(owner)
            .bind(handler)
            .execute(&mut *tx)
            .await;
        db(tx.rollback().await);
        assert!(
            refused
                .as_ref()
                .err()
                .and_then(|error| error.as_database_error())
                .and_then(|error| error.code())
                .is_some_and(|code| code == "23503"),
            "KJPG {owner}/{handler} must be refused by the handler registry"
        );
    }
}
fn tenant(id: &str) -> TenantId {
    ok(TenantId::new(id))
}
fn owner(id: &str) -> JobOwner {
    JobOwner::Tenant(tenant(id))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Existing,
    Active,
}
// The pause never supplies a fabricated parent truth: the actual Catalog helper
// is always called. `before` controls hint-staleness experiments only; after
// helper experiments hold the actual parent lock inside the production TX.
struct Pause {
    tenant: String,
    kind: Kind,
    before: bool,
    entered: Notify,
    release: Notify,
}
impl Pause {
    fn new(tenant: &str, kind: Kind, before: bool) -> Arc<Self> {
        Arc::new(Self {
            tenant: tenant.into(),
            kind,
            before,
            entered: Notify::new(),
            release: Notify::new(),
        })
    }
    async fn wait(&self) {
        assert!(
            tokio::time::timeout(Duration::from_secs(5), self.entered.notified())
                .await
                .is_ok(),
            "KJPG production seam did not reach controlled phase"
        );
    }
}
struct Fence {
    pause: Option<Arc<Pause>>,
    existing: AtomicUsize,
    active: AtomicUsize,
    limits: tokio::sync::Mutex<Vec<(i64, i64)>>,
}
impl Fence {
    fn new(pause: Option<Arc<Pause>>) -> Arc<Self> {
        Arc::new(Self {
            pause,
            existing: AtomicUsize::new(0),
            active: AtomicUsize::new(0),
            limits: tokio::sync::Mutex::new(Vec::new()),
        })
    }
    async fn pause(&self, t: &TenantId, kind: Kind, before: bool) {
        if let Some(pause) = &self.pause
            && pause.tenant == t.as_str()
            && pause.kind == kind
            && pause.before == before
        {
            pause.entered.notify_one();
            pause.release.notified().await;
        }
    }
    async fn observe_limits(&self, tx: &mut InTx<'_>) {
        let limits: (i64, i64) = db(sqlx::query_as(
            "SELECT l.setting::bigint,s.setting::bigint FROM pg_catalog.pg_settings l
             CROSS JOIN pg_catalog.pg_settings s WHERE l.name='lock_timeout'
             AND s.name='statement_timeout' AND l.unit='ms' AND s.unit='ms'",
        )
        .fetch_one(tx.connection())
        .await);
        assert!(limits.0 > 0 && limits.0 <= 2000 && limits.1 > 0 && limits.1 <= 5000);
        self.limits.lock().await.push(limits);
    }
}
#[async_trait]
impl TenantParentFence for Fence {
    async fn lock_existing(
        &self,
        tx: &mut InTx<'_>,
        t: &TenantId,
    ) -> flare_admin_kernel::api::Result<bool> {
        self.existing.fetch_add(1, Ordering::SeqCst);
        self.observe_limits(tx).await;
        self.pause(t, Kind::Existing, true).await;
        let value = job_parent::lock_existing(tx, t.as_str())
            .await
            .map_err(map_parent)?;
        if value {
            self.pause(t, Kind::Existing, false).await;
        }
        Ok(value)
    }
    async fn lock_active_claim_candidate(
        &self,
        tx: &mut InTx<'_>,
        t: &TenantId,
    ) -> flare_admin_kernel::api::Result<bool> {
        self.active.fetch_add(1, Ordering::SeqCst);
        self.observe_limits(tx).await;
        self.pause(t, Kind::Active, true).await;
        let value = job_parent::lock_active_claim_candidate(tx, t.as_str())
            .await
            .map_err(map_parent)?;
        if value {
            self.pause(t, Kind::Active, false).await;
        }
        Ok(value)
    }
}
fn repository(pool: &PgPool, fence: Arc<Fence>) -> Repository {
    Repository::new(pool.clone()).with_tenant_parent(fence)
}
async fn joined<T>(mut handle: tokio::task::JoinHandle<T>) -> T {
    match tokio::time::timeout(Duration::from_secs(5), &mut handle).await {
        Ok(Ok(value)) => value,
        Ok(Err(_)) => panic!("KJPG owned operation task failed"),
        Err(_) => {
            handle.abort();
            let _ = handle.await;
            panic!("KJPG owned operation exceeded phase wait");
        }
    }
}
async fn snapshot(pool: &PgPool) -> Value {
    db(sqlx::query_scalar("SELECT jsonb_build_object('jobs',COALESCE((SELECT jsonb_agg(to_jsonb(j) ORDER BY id) FROM platform_kernel.flare_jobs j),'[]'::jsonb),'runs',COALESCE((SELECT jsonb_agg(to_jsonb(r) ORDER BY id) FROM platform_kernel.flare_job_runs r),'[]'::jsonb))")
        .fetch_one(pool).await)
}
async fn one(pool: &PgPool, id: &str) -> Value {
    db(
        sqlx::query_scalar("SELECT to_jsonb(j) FROM platform_kernel.flare_jobs j WHERE id=$1")
            .bind(id)
            .fetch_one(pool)
            .await,
    )
}
async fn quiet(pool: &PgPool, ids: &[String]) {
    db(sqlx::query("UPDATE platform_kernel.flare_jobs SET enabled=false,run_requested=false,lease_until=0,lease_token=NULL WHERE id=ANY($1)")
        .bind(ids).execute(pool).await);
}
async fn requested(pool: &PgPool, id: &str, ordering: i64) {
    db(sqlx::query("UPDATE platform_kernel.flare_jobs SET enabled=false,run_requested=true,lease_until=0,lease_token=NULL,next_run_at=$2 WHERE id=$1")
        .bind(id).bind(ordering).execute(pool).await);
}
async fn parent_nowait(tx: &mut Transaction<'_, Postgres>, id: &str, expected_available: bool) {
    db(sqlx::query("SAVEPOINT kj_parent_probe")
        .execute(&mut **tx)
        .await);
    let result = sqlx::query_scalar::<_, String>(
        "SELECT id FROM platform_catalog.tenants WHERE id=$1 FOR UPDATE NOWAIT",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await;
    let available = matches!(result.as_ref(), Ok(Some(_)));
    let busy = result
        .as_ref()
        .err()
        .and_then(|error| error.as_database_error())
        .and_then(|error| error.code())
        .is_some_and(|code| code == "55P03");
    db(sqlx::query("ROLLBACK TO SAVEPOINT kj_parent_probe")
        .execute(&mut **tx)
        .await);
    db(sqlx::query("RELEASE SAVEPOINT kj_parent_probe")
        .execute(&mut **tx)
        .await);
    assert!(
        if expected_available { available } else { busy },
        "KJPG real parent lock probe did not match"
    );
}
async fn inactive_update_busy(tx: &mut Transaction<'_, Postgres>, id: &str) {
    // A stricter test-local100ms timeout observes the actual non-key UPDATE;
    // FOR UPDATE alone would not distinguish SHARE from weaker KEY SHARE.
    db(sqlx::query("SAVEPOINT kj_active_probe")
        .execute(&mut **tx)
        .await);
    db(
        sqlx::query("SELECT set_config('lock_timeout','100ms',true)")
            .execute(&mut **tx)
            .await,
    );
    let result = sqlx::query("UPDATE platform_catalog.tenants SET is_active=false WHERE id=$1")
        .bind(id)
        .execute(&mut **tx)
        .await;
    let busy = result
        .as_ref()
        .err()
        .and_then(|error| error.as_database_error())
        .and_then(|error| error.code())
        .is_some_and(|code| code == "55P03");
    db(sqlx::query("ROLLBACK TO SAVEPOINT kj_active_probe")
        .execute(&mut **tx)
        .await);
    db(sqlx::query("RELEASE SAVEPOINT kj_active_probe")
        .execute(&mut **tx)
        .await);
    assert!(
        busy,
        "KJPG actual inactive UPDATE was not excluded by Catalog SHARE"
    );
}
async fn pid(pool: &PgPool) -> i32 {
    db(sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(pool)
        .await)
}
async fn wait_lock(tx: &mut Transaction<'_, Postgres>, backend: i32) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        db(sqlx::query("SELECT pg_stat_clear_snapshot()")
            .execute(&mut **tx)
            .await);
        let waiting: bool = db(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE pid=$1 AND wait_event_type='Lock' AND state='active')")
            .bind(backend).fetch_one(&mut **tx).await);
        if waiting {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "KJPG did not observe actual PG lock wait"
        );
        tokio::task::yield_now().await;
    }
}
async fn backend_clean(tx: &mut Transaction<'_, Postgres>, backend: i32) -> bool {
    db(sqlx::query("SELECT pg_stat_clear_snapshot()")
        .execute(&mut **tx)
        .await);
    db(sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM pg_stat_activity WHERE pid=$1 AND (xact_start IS NOT NULL OR state='active')) AND NOT EXISTS(SELECT 1 FROM pg_locks WHERE pid=$1 AND locktype IN ('tuple','transactionid','advisory'))")
        .bind(backend).fetch_one(&mut **tx).await)
}
async fn finish(repo: &Repository, claim: &Claim) {
    ok(repo
        .finish(claim, Outcome::Success(json!({"fixture":"done"})))
        .await);
}
async fn claim_id(repo: &Repository, expected: &str) -> Claim {
    let value = ok(repo.claim().await).unwrap_or_else(|| panic!("KJPG expected actual claim"));
    assert!(value.job_id == expected, "KJPG claim identity mismatch");
    value
}

async fn run() {
    let raw = std::env::var("PLATFORM_CONTEXT_TEST_DATABASE_URL")
        .unwrap_or_else(|_| panic!("KJPG explicit private URL required"));
    let tag = std::env::var("PLATFORM_CONTEXT_TEST_OWNER")
        .unwrap_or_else(|_| panic!("KJPG ownership comment required"));
    let migrator = std::env::var("PLATFORM_CONTEXT_TEST_DATABASE_OWNER")
        .unwrap_or_else(|_| panic!("KJPG database owner role required"));
    let options = PgConnectOptions::from_str(&raw)
        .unwrap_or_else(|_| panic!("KJPG invalid URL (value withheld)"));
    assert!(
        options.get_host() == "127.0.0.1"
            && options.get_socket().is_none()
            && options.get_port() == 19886
    );
    let database = options
        .get_database()
        .unwrap_or_else(|| panic!("KJPG explicit database required"))
        .to_owned();
    let nonce = database
        .strip_prefix("codex_context_kj_")
        .unwrap_or_else(|| panic!("KJPG owned namespace required"))
        .to_owned();
    assert!(
        nonce.len() == 16
            && nonce
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
    assert!(
        tag == format!("codex-r4-context:{nonce}:kj") && migrator == format!("ctx_kj_mig_{nonce}")
    );
    assert!(options.get_username() == format!("ctx_kj_rt_{nonce}"));
    let configure = |name: &str| {
        options.clone().application_name(name).options([
            ("search_path", "public"),
            ("statement_timeout", "10000"),
            ("lock_timeout", "0"),
        ])
    };
    let pool = db(PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(configure("codex-kjpg-runtime"))
        .await);
    let peer = db(PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(configure("codex-kjpg-peer"))
        .await);
    let (actual_db, actual_user, comment, db_owner, superuser, createdb, createrole, api, worker, search):
        (String,String,Option<String>,String,bool,bool,bool,bool,bool,String) = db(sqlx::query_as("SELECT current_database(),current_user,shobj_description(d.oid,'pg_database'),pg_get_userbyid(d.datdba),r.rolsuper,r.rolcreatedb,r.rolcreaterole,pg_has_role(current_user,'platform_api','MEMBER'),pg_has_role(current_user,'platform_worker','MEMBER'),current_setting('search_path') FROM pg_database d JOIN pg_roles r ON r.rolname=current_user WHERE d.datname=current_database()")
            .fetch_one(&pool).await);
    assert!(
        actual_db == database
            && actual_user == format!("ctx_kj_rt_{nonce}")
            && comment.as_deref() == Some(tag.as_str())
            && db_owner == migrator
    );
    assert!(!superuser && !createdb && !createrole && api && worker && search == "public");
    assert!(
        flare_admin::bootstrap::initial::schema::validate(
            &pool,
            &flare_admin::bootstrap::wire::iam::host().unwrap().catalog
        )
        .await
        .is_ok(),
        "KJPG requires this build's initial model"
    );
    // The tenant reference crosses contexts, so it is checked by the adapters, not a foreign
    // key; the only foreign key is the kernel's own handler registry.
    let (constraints, foreign): (i64, i64) = db(sqlx::query_as("SELECT count(*) FILTER (WHERE conname IN ('flare_jobs_owner_valid','flare_jobs_handler_registered')),count(*) FILTER (WHERE contype='f' AND confrelid<>'platform_kernel.job_handlers'::regclass) FROM pg_constraint WHERE conrelid='platform_kernel.flare_jobs'::regclass").fetch_one(&pool).await);
    assert!(constraints == 2, "KJPG initial constraints must remain");
    assert!(foreign == 0, "KJPG no cross-context foreign key");
    handlers_registered(&pool).await;
    registry_verified(&pool).await;
    let mut denied_ddl = db(pool.begin().await);
    let denied = sqlx::query("CREATE TABLE platform_kernel.kjpg_denied_probe(value integer)")
        .execute(&mut *denied_ddl)
        .await;
    let denied_code = denied
        .as_ref()
        .err()
        .and_then(|error| error.as_database_error())
        .and_then(|error| error.code())
        .is_some_and(|code| code == "42501");
    db(denied_ddl.rollback().await);
    assert!(
        denied_code,
        "KJPG runtime CREATE must be denied without granting DDL"
    );
    mark(1);

    let seed: Vec<(String, bool, bool, i64)> = db(sqlx::query_as(
        "SELECT id,enabled,run_requested,next_run_at FROM platform_kernel.flare_jobs ORDER BY id",
    )
    .fetch_all(&pool)
    .await);
    let seed_ids: Vec<String> = seed.iter().map(|row| row.0.clone()).collect();
    quiet(&pool, &seed_ids).await;
    let mut tenants = Vec::new();
    for (label, active) in [
        ("a", true),
        ("b", true),
        ("inactive", false),
        ("removed", true),
        ("purged", true),
    ] {
        let id: String = db(sqlx::query_scalar("INSERT INTO platform_catalog.tenants(code,name,is_active) VALUES($1,$2,$3) RETURNING id")
            .bind(format!("kj-{nonce}-{label}")).bind(format!("KJPG {label}")).bind(active).fetch_one(&pool).await);
        tenants.push(id);
    }
    let a = tenants[0].clone();
    let b = tenants[1].clone();
    let inactive = tenants[2].clone();
    let fence = Fence::new(None);
    let repo = repository(&pool, fence.clone());
    let ja = ok(repo.save(&owner(&a), None, job("A", false)).await);
    let jb = ok(repo.save(&owner(&b), None, job("B", false)).await);
    let ji = ok(repo
        .save(&owner(&inactive), None, job("Inactive", false))
        .await);
    let jg = ok(repo
        .save(
            &JobOwner::Platform,
            None,
            job(&format!("KJPG-global-{nonce}"), true),
        )
        .await);
    let ids = vec![ja.clone(), jb.clone(), ji.clone(), jg.clone()];
    assert!(fence.existing.load(Ordering::SeqCst) == 3 && fence.active.load(Ordering::SeqCst) == 0);
    assert!(*fence.limits.lock().await == vec![(2000, 5000); 3]);
    let after_commit: (String, String) = db(sqlx::query_as(
        "SELECT current_setting('lock_timeout'),current_setting('statement_timeout')",
    )
    .fetch_one(&pool)
    .await);
    assert!(
        after_commit == ("0".into(), "10s".into()),
        "Kernel LOCAL limits leaked after commit"
    );
    // Real owned TX must retain a stricter inherited cap and not leak LOCAL
    // settings into its session. This is additional evidence inside group002,
    // not a changed recovery timeout or a new business-group denominator.
    db(sqlx::query("SELECT pg_catalog.set_config('lock_timeout','500ms',false),pg_catalog.set_config('statement_timeout','1500ms',false)")
        .execute(&pool).await);
    ok(repo
        .save(&owner(&a), Some(ja.clone()), job("A", false))
        .await);
    assert!(fence.limits.lock().await.last() == Some(&(500, 1500)));
    let inherited: (String, String) = db(sqlx::query_as(
        "SELECT current_setting('lock_timeout'),current_setting('statement_timeout')",
    )
    .fetch_one(&pool)
    .await);
    assert!(inherited == ("500ms".into(), "1500ms".into()));
    db(sqlx::query("SELECT pg_catalog.set_config('lock_timeout','0',false),pg_catalog.set_config('statement_timeout','10s',false)")
        .execute(&pool).await);
    mark(2);

    // Hold the only actual runtime connection; an accidental acquire would
    // wait for the unchanged5s pool timeout, not return inside this200ms probe.
    // A closed-pool Unavailable would NOT distinguish a hidden acquire.
    let unattached_before = snapshot(&pool).await;
    let held = db(pool.acquire().await);
    let unattached = Repository::new(pool.clone());
    let fake = Claim {
        job_id: ja.clone(),
        owner: owner(&a),
        handler: "dictionary.statistics".into(),
        params: json!({}),
        run_id: "absent".into(),
    };
    assert!(matches!(
        tokio::time::timeout(
            Duration::from_millis(200),
            unattached.save(&owner(&a), None, job("Unattached", false))
        )
        .await,
        Ok(Err(Error::Unavailable))
    ));
    assert!(matches!(
        tokio::time::timeout(
            Duration::from_millis(200),
            unattached.delete(&owner(&a), &ja)
        )
        .await,
        Ok(Err(Error::Unavailable))
    ));
    assert!(matches!(
        tokio::time::timeout(
            Duration::from_millis(200),
            unattached.trigger(&owner(&a), &ja)
        )
        .await,
        Ok(Err(Error::Unavailable))
    ));
    assert!(matches!(
        tokio::time::timeout(
            Duration::from_millis(200),
            unattached.finish(&fake, Outcome::Failed)
        )
        .await,
        Ok(Err(Error::Unavailable))
    ));
    drop(held);
    assert!(snapshot(&pool).await == unattached_before);
    mark(3);

    ok(repo
        .save(
            &owner(&inactive),
            Some(ji.clone()),
            job("Inactive corrected", false),
        )
        .await);
    ok(repo.trigger(&owner(&inactive), &ji).await);
    assert!(ok(repo.claim().await).is_none());
    quiet(&pool, std::slice::from_ref(&ji)).await;
    requested(&pool, &jg, 1).await;
    let untouched_count =
        fence.existing.load(Ordering::SeqCst) + fence.active.load(Ordering::SeqCst);
    let global = claim_id(&Repository::new(pool.clone()), &jg).await;
    finish(&Repository::new(pool.clone()), &global).await;
    assert!(
        fence.existing.load(Ordering::SeqCst) + fence.active.load(Ordering::SeqCst)
            == untouched_count
    );
    mark(4);

    let unknown = "99999999999999999999";
    let before = snapshot(&pool).await;
    assert!(matches!(
        repo.save(&owner(unknown), None, job("Absent", false)).await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        repo.delete(&owner(unknown), &ja).await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        repo.trigger(&owner(unknown), &ja).await,
        Err(Error::NotFound)
    ));
    let missing = Claim {
        owner: owner(unknown),
        ..fake.clone()
    };
    ok(repo.finish(&missing, Outcome::Failed).await);
    // Actual driver error, not a fake throwing adapter, must remain Unavailable.
    let mut error_tx = db(pool.begin().await);
    assert!(
        sqlx::query("SELECT 1/0")
            .execute(&mut *error_tx)
            .await
            .is_err()
    );
    assert!(matches!(
        job_parent::lock_existing(&mut InTx::of(&mut error_tx), &a).await,
        Err(JobParentError::Unavailable)
    ));
    assert!(matches!(
        job_parent::lock_active_claim_candidate(&mut InTx::of(&mut error_tx), &a).await,
        Err(JobParentError::Unavailable)
    ));
    db(error_tx.rollback().await);
    assert!(
        snapshot(&pool).await == before,
        "KJPG missing-parent effects"
    );
    mark(5);

    // Parent deletion commits first; save really waited for its row lock.
    let removed = tenants[3].clone();
    let backend = pid(&pool).await;
    let mut blocker = db(peer.begin().await);
    db(
        sqlx::query("DELETE FROM platform_catalog.tenants WHERE id=$1")
            .bind(&removed)
            .execute(&mut *blocker)
            .await,
    );
    let write_repo = repo.clone();
    let write_owner = owner(&removed);
    let writer = tokio::spawn(async move {
        write_repo
            .save(&write_owner, None, job("Deleted first", false))
            .await
    });
    wait_lock(&mut blocker, backend).await;
    db(blocker.commit().await);
    assert!(matches!(joined(writer).await, Err(Error::NotFound)));
    let orphan: i64 = db(sqlx::query_scalar(
        "SELECT count(*) FROM platform_kernel.flare_jobs WHERE tenant_id=$1",
    )
    .bind(&removed)
    .fetch_one(&pool)
    .await);
    assert!(orphan == 0);
    mark(6);

    let pause = Pause::new(&a, Kind::Existing, false);
    let writer_repo = repository(&pool, Fence::new(Some(pause.clone())));
    let write_owner = owner(&a);
    let writer = tokio::spawn(async move {
        writer_repo
            .save(&write_owner, None, job("Parent held", false))
            .await
    });
    pause.wait().await;
    let mut observer = db(peer.begin().await);
    parent_nowait(&mut observer, &a, false).await;
    pause.release.notify_one();
    let extra = ok(joined(writer).await);
    parent_nowait(&mut observer, &a, true).await;
    db(observer.rollback().await);
    ok(repo.delete(&owner(&a), &extra).await);
    mark(7);

    for deleting in [false, true] {
        let exact = ok(repo
            .save(
                &owner(&a),
                None,
                job(
                    if deleting {
                        "Delete guard"
                    } else {
                        "Trigger guard"
                    },
                    false,
                ),
            )
            .await);
        let pause = Pause::new(&a, Kind::Existing, false);
        let writer_repo = repository(&pool, Fence::new(Some(pause.clone())));
        let write_owner = owner(&a);
        let exact_id = exact.clone();
        let writer = tokio::spawn(async move {
            if deleting {
                writer_repo.delete(&write_owner, &exact_id).await
            } else {
                writer_repo.trigger(&write_owner, &exact_id).await
            }
        });
        pause.wait().await;
        let mut observer = db(peer.begin().await);
        parent_nowait(&mut observer, &a, false).await;
        let unchanged: bool = db(sqlx::query_scalar(
            "SELECT NOT run_requested FROM platform_kernel.flare_jobs WHERE id=$1",
        )
        .bind(&exact)
        .fetch_one(&mut *observer)
        .await);
        assert!(unchanged);
        pause.release.notify_one();
        ok(joined(writer).await);
        db(observer.rollback().await);
        if !deleting {
            quiet(&pool, std::slice::from_ref(&exact)).await;
            ok(repo.delete(&owner(&a), &exact).await);
        }
    }
    requested(&pool, &ja, 10).await;
    let queued_before = snapshot(&pool).await;
    assert!(matches!(
        repo.trigger(&owner(&a), &ja).await,
        Err(Error::Conflict(_))
    ));
    // Queueing is not a running lease: save/delete retain their original
    // lease-only predicate. Test only the actual wrong-owner no-effect boundary.
    assert!(matches!(
        repo.delete(&owner(&b), &ja).await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        repo.trigger(&owner(&b), &ja).await,
        Err(Error::NotFound)
    ));
    assert!(snapshot(&pool).await == queued_before);
    quiet(&pool, &ids).await;
    mark(8);

    // Actual normal claim and run lease are close to 90s, not a changed budget.
    requested(&pool, &ja, 10).await;
    db(sqlx::query("UPDATE platform_kernel.flare_jobs SET enabled=true,run_requested=false,next_run_at=ms_now()-10000 WHERE id=$1")
        .bind(&jb).execute(&pool).await);
    let claimed = claim_id(&repo, &ja).await;
    let (source, run_lease, job_lease, token, matching_params): (String,i64,i64,Option<String>,bool) = db(sqlx::query_as("SELECT r.trigger_source,r.lease_until-ms_now(),j.lease_until-ms_now(),j.lease_token,r.params=j.params FROM platform_kernel.flare_job_runs r JOIN platform_kernel.flare_jobs j ON j.id=r.job_id WHERE r.id=$1")
        .bind(&claimed.run_id).fetch_one(&pool).await);
    assert!(
        source == "manual"
            && (80_000..=90_000).contains(&run_lease)
            && (80_000..=90_000).contains(&job_lease)
            && token.as_deref() == Some(claimed.run_id.as_str())
            && matching_params
    );
    finish(&repo, &claimed).await;
    quiet(&pool, &ids).await;
    mark(9);

    // Exact first job is busy; the original cursor must continue to B.
    requested(&pool, &ja, 10).await;
    requested(&pool, &jb, 20).await;
    let a_before = one(&pool, &ja).await;
    let mut blocker = db(peer.begin().await);
    db(
        sqlx::query("SELECT id FROM platform_kernel.flare_jobs WHERE id=$1 FOR UPDATE")
            .bind(&ja)
            .fetch_one(&mut *blocker)
            .await,
    );
    let claimed = claim_id(&repo, &jb).await;
    assert!(one(&pool, &ja).await == a_before);
    db(blocker.rollback().await);
    finish(&repo, &claimed).await;
    quiet(&pool, &ids).await;
    mark(10);

    requested(&pool, &ja, 10).await;
    requested(&pool, &jb, 20).await;
    let a_before = one(&pool, &ja).await;
    let mut blocker = db(peer.begin().await);
    db(
        sqlx::query("SELECT id FROM platform_catalog.tenants WHERE id=$1 FOR UPDATE")
            .bind(&a)
            .fetch_one(&mut *blocker)
            .await,
    );
    let claimed = claim_id(&repo, &jb).await;
    assert!(one(&pool, &ja).await == a_before);
    db(blocker.rollback().await);
    finish(&repo, &claimed).await;
    quiet(&pool, &ids).await;
    mark(11);

    // A's Catalog SHARE must be released by real ROLLBACK TO while B's TX is
    // still active, not merely by the final claim COMMIT.
    requested(&pool, &ja, 10).await;
    requested(&pool, &jb, 20).await;
    let pause = Pause::new(&b, Kind::Active, false);
    let claim_repo = repository(&pool, Fence::new(Some(pause.clone())));
    let mut blocker = db(peer.begin().await);
    db(
        sqlx::query("SELECT id FROM platform_kernel.flare_jobs WHERE id=$1 FOR UPDATE")
            .bind(&ja)
            .fetch_one(&mut *blocker)
            .await,
    );
    let claimer = tokio::spawn(async move { claim_repo.claim().await });
    pause.wait().await;
    parent_nowait(&mut blocker, &a, true).await;
    parent_nowait(&mut blocker, &b, false).await;
    pause.release.notify_one();
    let claimed = ok(joined(claimer).await).unwrap_or_else(|| panic!("KJPG B claim missing"));
    assert!(claimed.job_id == jb);
    db(blocker.rollback().await);
    finish(&repo, &claimed).await;
    quiet(&pool, &ids).await;
    mark(12);

    // Real cursor hint becomes stale between FETCH and Catalog guard: all four
    // variants must reject A using the exact, current job predicate.
    for change in ["owner", "lease", "eligibility", "deleted"] {
        let exact = ok(repo
            .save(&owner(&a), None, job(&format!("Stale {change}"), false))
            .await);
        requested(&pool, &exact, 10).await;
        requested(&pool, &jb, 20).await;
        let pause = Pause::new(&a, Kind::Active, true);
        let claim_repo = repository(&pool, Fence::new(Some(pause.clone())));
        let claimer = tokio::spawn(async move { claim_repo.claim().await });
        pause.wait().await;
        match change {
            "owner" => {
                db(
                    sqlx::query("UPDATE platform_kernel.flare_jobs SET tenant_id=$2 WHERE id=$1")
                        .bind(&exact)
                        .bind(&b)
                        .execute(&peer)
                        .await,
                );
            }
            "lease" => {
                db(sqlx::query(
                    "UPDATE platform_kernel.flare_jobs SET lease_until=ms_now()+90000 WHERE id=$1",
                )
                .bind(&exact)
                .execute(&peer)
                .await);
            }
            "eligibility" => {
                db(sqlx::query("UPDATE platform_kernel.flare_jobs SET enabled=false,run_requested=false WHERE id=$1").bind(&exact).execute(&peer).await);
            }
            "deleted" => {
                ok(repository(&peer, Fence::new(None))
                    .delete(&owner(&a), &exact)
                    .await);
            }
            _ => unreachable!(),
        }
        pause.release.notify_one();
        let claimed =
            ok(joined(claimer).await).unwrap_or_else(|| panic!("KJPG stale fallback missing"));
        assert!(claimed.job_id == jb);
        finish(&repo, &claimed).await;
        quiet(&pool, &ids).await;
        if change != "deleted" {
            quiet(&pool, std::slice::from_ref(&exact)).await;
            ok(repo
                .delete(&owner(if change == "owner" { &b } else { &a }), &exact)
                .await);
        }
    }
    mark(13);

    requested(&pool, &ja, 10).await;
    let pause = Pause::new(&a, Kind::Active, false);
    let claim_repo = repository(&pool, Fence::new(Some(pause.clone())));
    let claimer = tokio::spawn(async move { claim_repo.claim().await });
    pause.wait().await;
    let mut observer = db(peer.begin().await);
    parent_nowait(&mut observer, &a, false).await;
    inactive_update_busy(&mut observer, &a).await;
    pause.release.notify_one();
    let claimed =
        ok(joined(claimer).await).unwrap_or_else(|| panic!("KJPG active guarded claim missing"));
    parent_nowait(&mut observer, &a, true).await;
    db(observer.rollback().await);
    finish(&repo, &claimed).await;
    quiet(&pool, &ids).await;
    // If the peer wins before the actual Catalog guard, the hint is skipped.
    requested(&pool, &ja, 10).await;
    requested(&pool, &jb, 20).await;
    let pause = Pause::new(&a, Kind::Active, true);
    let claim_repo = repository(&pool, Fence::new(Some(pause.clone())));
    let claimer = tokio::spawn(async move { claim_repo.claim().await });
    pause.wait().await;
    db(
        sqlx::query("UPDATE platform_catalog.tenants SET is_active=false WHERE id=$1")
            .bind(&a)
            .execute(&peer)
            .await,
    );
    pause.release.notify_one();
    let claimed =
        ok(joined(claimer).await).unwrap_or_else(|| panic!("KJPG inactive fallback missing"));
    assert!(claimed.job_id == jb);
    finish(&repo, &claimed).await;
    db(
        sqlx::query("UPDATE platform_catalog.tenants SET is_active=true WHERE id=$1")
            .bind(&a)
            .execute(&pool)
            .await,
    );
    quiet(&pool, &ids).await;
    mark(14);

    // Invalid cron comes from fixture corruption, not relaxed public validation.
    let invalid = ok(repo
        .save(&owner(&a), None, job("Invalid cron", false))
        .await);
    db(sqlx::query("UPDATE platform_kernel.flare_jobs SET cron='invalid-kjpg',enabled=true,run_requested=true,next_run_at=10 WHERE id=$1")
        .bind(&invalid).execute(&pool).await);
    let pause = Pause::new(&a, Kind::Active, false);
    let claim_repo = repository(&pool, Fence::new(Some(pause.clone())));
    let claimer = tokio::spawn(async move { claim_repo.claim().await });
    pause.wait().await;
    let mut observer = db(peer.begin().await);
    parent_nowait(&mut observer, &a, false).await;
    pause.release.notify_one();
    assert!(ok(joined(claimer).await).is_none());
    parent_nowait(&mut observer, &a, true).await;
    db(observer.rollback().await);
    let state = one(&pool, &invalid).await;
    let failed: i64 = db(sqlx::query_scalar("SELECT count(*) FROM platform_kernel.flare_job_runs WHERE job_id=$1 AND status='failed' AND trigger_source='manual' AND tenant_id=$2 AND output ? 'error'")
        .bind(&invalid).bind(&a).fetch_one(&pool).await);
    assert!(state["enabled"] == false && state["run_requested"] == false && failed == 1);
    ok(repo.delete(&owner(&a), &invalid).await);
    mark(15);

    // Setup-only runs preserve full expired sweep scope, including inactive and
    // disabled jobs. A later real unattached named claim fails after maintenance.
    let mut maintenance_ids = Vec::new();
    let global_owner = "*".to_owned();
    for (number, t, j, expired) in [
        (1, &a, &ja, true),
        (2, &inactive, &ji, true),
        (3, &global_owner, &jg, true),
        (4, &b, &jb, false),
    ] {
        let id = format!("kjpg-{nonce}-maintenance-{number}");
        db(sqlx::query("INSERT INTO platform_kernel.flare_job_runs(id,tenant_id,job_id,handler,params,status,trigger_source,lease_until) SELECT $1,tenant_id,id,handler,params,'running','fixture',ms_now()+$2 FROM platform_kernel.flare_jobs WHERE id=$3 AND tenant_id=$4")
            .bind(&id).bind(if expired { -1_i64 } else { 90000_i64 }).bind(j).bind(t).execute(&pool).await);
        maintenance_ids.push(id);
    }
    let maintenance_before: Vec<Value> = db(sqlx::query_scalar(
        "SELECT to_jsonb(r) FROM platform_kernel.flare_job_runs r WHERE id=ANY($1) ORDER BY id",
    )
    .bind(&maintenance_ids)
    .fetch_all(&pool)
    .await);
    requested(&pool, &ja, 10).await;
    assert!(matches!(
        Repository::new(pool.clone()).claim().await,
        Err(Error::Unavailable)
    ));
    let statuses: Vec<(String, String)> = db(sqlx::query_as(
        "SELECT id,status FROM platform_kernel.flare_job_runs WHERE id=ANY($1) ORDER BY id",
    )
    .bind(&maintenance_ids)
    .fetch_all(&pool)
    .await);
    assert!(
        statuses.len() == 4
            && statuses.iter().filter(|row| row.1 == "timed_out").count() == 3
            && statuses.iter().filter(|row| row.1 == "running").count() == 1
    );
    let maintenance_after: Vec<Value> = db(sqlx::query_scalar(
        "SELECT to_jsonb(r) FROM platform_kernel.flare_job_runs r WHERE id=ANY($1) ORDER BY id",
    )
    .bind(&maintenance_ids)
    .fetch_all(&pool)
    .await);
    assert!(maintenance_before.len() == 4 && maintenance_after.len() == 4);
    for row in maintenance_after.iter().take(3) {
        assert!(
            row["status"] == "timed_out"
                && !row["finished_at"].is_null()
                && row["output"] == json!({"error":"worker lease expired"})
        );
    }
    assert!(maintenance_after[3] == maintenance_before[3]);
    quiet(&pool, &ids).await;
    mark(16);

    // A held expired run is skipped by current maintenance.
    db(sqlx::query("UPDATE platform_kernel.flare_job_runs SET status='running',finished_at=NULL,lease_until=ms_now()-1 WHERE id=$1")
        .bind(&maintenance_ids[0]).execute(&pool).await);
    requested(&pool, &ja, 10).await;
    let mut blocker = db(peer.begin().await);
    db(
        sqlx::query("SELECT id FROM platform_kernel.flare_job_runs WHERE id=$1 FOR UPDATE")
            .bind(&maintenance_ids[0])
            .fetch_one(&mut *blocker)
            .await,
    );
    // Current maintenance skips held runs so one stale lease cannot stall unrelated claims.
    let claimed = ok(tokio::time::timeout(Duration::from_secs(2), repo.claim())
        .await
        .expect("KJPG SKIP LOCKED maintenance stalled"))
    .unwrap_or_else(|| panic!("KJPG maintenance continuation missing"));
    let held_status: String = db(sqlx::query_scalar(
        "SELECT status FROM platform_kernel.flare_job_runs WHERE id=$1",
    )
    .bind(&maintenance_ids[0])
    .fetch_one(&mut *blocker)
    .await);
    assert_eq!(held_status, "running", "held run must be skipped");
    db(blocker.rollback().await);
    assert!(claimed.job_id == ja);
    finish(&repo, &claimed).await;
    quiet(&pool, &ids).await;
    mark(17);

    requested(&pool, &ja, 10).await;
    let claimed = claim_id(&repo, &ja).await;
    let before = snapshot(&pool).await;
    assert!(matches!(
        repo.save(
            &owner(&a),
            Some(ja.clone()),
            job("Lease blocked update", false)
        )
        .await,
        Err(Error::Conflict(_))
    ));
    assert!(matches!(
        repo.delete(&owner(&a), &ja).await,
        Err(Error::Conflict(_))
    ));
    assert!(matches!(
        repo.trigger(&owner(&a), &ja).await,
        Err(Error::Conflict(_))
    ));
    assert!(matches!(
        repo.save(
            &owner(&b),
            Some(ja.clone()),
            job("Wrong owner update", false)
        )
        .await,
        Err(Error::NotFound)
    ));
    let wrong_token = Claim {
        run_id: "kjpg-incorrect-token".into(),
        ..claimed.clone()
    };
    let wrong_owner = Claim {
        owner: owner(&b),
        ..claimed.clone()
    };
    ok(repo.finish(&wrong_token, Outcome::Failed).await);
    ok(repo.finish(&wrong_owner, Outcome::Failed).await);
    assert!(snapshot(&pool).await == before);
    db(
        sqlx::query("UPDATE platform_kernel.flare_jobs SET lease_until=ms_now()-1 WHERE id=$1")
            .bind(&ja)
            .execute(&pool)
            .await,
    );
    let expired = snapshot(&pool).await;
    ok(repo.finish(&claimed, Outcome::Failed).await);
    assert!(snapshot(&pool).await == expired);
    db(
        sqlx::query("UPDATE platform_kernel.flare_jobs SET lease_until=ms_now()+90000 WHERE id=$1")
            .bind(&ja)
            .execute(&pool)
            .await,
    );
    finish(&repo, &claimed).await;
    let terminal = snapshot(&pool).await;
    ok(repo.finish(&claimed, Outcome::TimedOut).await);
    assert!(snapshot(&pool).await == terminal);
    quiet(&pool, &ids).await;
    mark(18);

    let purged = tenants[4].clone();
    let jp = ok(repo
        .save(&owner(&purged), None, job("Purge finish", false))
        .await);
    requested(&pool, &jp, 10).await;
    let claimed = claim_id(&repo, &jp).await;
    let global_rows: Value = db(sqlx::query_scalar("SELECT jsonb_build_object('jobs',COALESCE((SELECT jsonb_agg(to_jsonb(j) ORDER BY id) FROM platform_kernel.flare_jobs j WHERE tenant_id='*'),'[]'::jsonb))").fetch_one(&pool).await);
    let backend = pid(&pool).await;
    let mut blocker = db(peer.begin().await);
    db(
        sqlx::query("SELECT id FROM platform_catalog.tenants WHERE id=$1 FOR UPDATE")
            .bind(&purged)
            .fetch_one(&mut *blocker)
            .await,
    );
    let finish_repo = repo.clone();
    let finisher = tokio::spawn(async move { finish_repo.finish(&claimed, Outcome::Failed).await });
    wait_lock(&mut blocker, backend).await;
    ok(purge_tenant(&mut blocker, &tenant(&purged)).await);
    db(
        sqlx::query("DELETE FROM platform_catalog.tenants WHERE id=$1")
            .bind(&purged)
            .execute(&mut *blocker)
            .await,
    );
    db(blocker.commit().await);
    ok(joined(finisher).await);
    let left: i64 = db(sqlx::query_scalar("SELECT (SELECT count(*) FROM platform_kernel.flare_jobs WHERE tenant_id=$1)+(SELECT count(*) FROM platform_kernel.flare_job_runs WHERE tenant_id=$1)").bind(&purged).fetch_one(&pool).await);
    assert!(left == 0);
    let global_after: Value = db(sqlx::query_scalar("SELECT jsonb_build_object('jobs',COALESCE((SELECT jsonb_agg(to_jsonb(j) ORDER BY id) FROM platform_kernel.flare_jobs j WHERE tenant_id='*'),'[]'::jsonb))").fetch_one(&pool).await);
    assert!(global_after == global_rows);
    mark(19);

    for isolation in ["REPEATABLE READ", "SERIALIZABLE"] {
        let mut tx = db(pool.begin().await);
        let setting = format!("SET TRANSACTION ISOLATION LEVEL {isolation}");
        db(sqlx::query(&setting).execute(&mut *tx).await);
        assert!(matches!(
            job_parent::lock_existing(&mut InTx::of(&mut tx), &a).await,
            Err(JobParentError::NotReadCommitted)
        ));
        assert!(matches!(
            job_parent::lock_active_claim_candidate(&mut InTx::of(&mut tx), &a).await,
            Err(JobParentError::NotReadCommitted)
        ));
        let unchanged: String = db(sqlx::query_scalar(
            "SELECT current_setting('transaction_isolation')",
        )
        .fetch_one(&mut *tx)
        .await);
        assert!(unchanged.to_ascii_uppercase() == isolation);
        db(tx.rollback().await);
    }
    mark(20);

    // Keep the blocker held through abort/reap, <=5s acquire+SELECT1, backend
    // cleanliness and full row comparison. No early blocker release or bigger
    // statement timeout converts a failed rollback into PASS.
    for saving in [true, false] {
        quiet(&pool, &ids).await;
        if !saving {
            requested(&pool, &ja, 10).await;
        }
        let before = snapshot(&pool).await;
        let old_backend = pid(&pool).await;
        let mut blocker = db(peer.begin().await);
        if saving {
            db(
                sqlx::query("SELECT id FROM platform_catalog.tenants WHERE id=$1 FOR UPDATE")
                    .bind(&a)
                    .fetch_one(&mut *blocker)
                    .await,
            );
        } else {
            // Claim skips held candidate rows, but its maintenance must acquire this table lock.
            // Holding a table lock gives cancellation a real wait without changing SKIP LOCKED.
            db(sqlx::query(
                "LOCK TABLE platform_kernel.flare_job_runs IN SHARE ROW EXCLUSIVE MODE",
            )
            .execute(&mut *blocker)
            .await);
        }
        let before = if saving {
            before
        } else {
            snapshot(&pool).await
        };
        let write_repo = repo.clone();
        let write_owner = owner(&a);
        let handle = tokio::spawn(async move {
            if saving {
                write_repo
                    .save(&write_owner, None, job("Cancelled save", false))
                    .await
                    .map(|_| ())
            } else {
                write_repo.claim().await.map(|_| ())
            }
        });
        wait_lock(&mut blocker, old_backend).await;
        handle.abort();
        assert!(handle.await.is_err());
        let recovery_started = tokio::time::Instant::now();
        let recover = tokio::time::timeout(Duration::from_secs(5), async {
            let mut connection = pool.acquire().await?;
            let value: i32 = sqlx::query_scalar("SELECT 1")
                .fetch_one(&mut *connection)
                .await?;
            let limits: (String, String) = sqlx::query_as(
                "SELECT current_setting('lock_timeout'),current_setting('statement_timeout')",
            )
            .fetch_one(&mut *connection)
            .await?;
            Ok::<bool, sqlx::Error>(value == 1 && limits == ("0".into(), "10s".into()))
        })
        .await;
        let recovery_ok = matches!(recover, Ok(Ok(true)));
        let clean = backend_clean(&mut blocker, old_backend).await;
        println!(
            "Kernel held-blocker recovery saving={saving} elapsed_ms={} recovery_ok={recovery_ok} backend_clean={clean}",
            recovery_started.elapsed().as_millis()
        );
        let actual: Value = db(sqlx::query_scalar("SELECT jsonb_build_object('jobs',COALESCE((SELECT jsonb_agg(to_jsonb(j) ORDER BY id) FROM platform_kernel.flare_jobs j),'[]'::jsonb),'runs',COALESCE((SELECT jsonb_agg(to_jsonb(r) ORDER BY id) FROM platform_kernel.flare_job_runs r),'[]'::jsonb))").fetch_one(&mut *blocker).await);
        // Clean up only AFTER the verdict values exist; never hide the failure.
        db(blocker.rollback().await);
        assert!(
            recovery_ok && clean && actual == before,
            "KJPG held-blocker cancellation failed same-pool5s/backend/full-row criteria"
        );
    }
    mark(21);

    // Exact new tenant/job/run IDs; seed scheduling fields restored separately.
    // The owned driver removes the disposable DB, not an installation restore.
    db(sqlx::query(
        "DELETE FROM platform_kernel.flare_job_runs WHERE tenant_id=ANY($1) OR job_id=$2",
    )
    .bind(&tenants)
    .bind(&jg)
    .execute(&pool)
    .await);
    for id in &tenants {
        let exists: bool = db(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM platform_catalog.tenants WHERE id=$1)",
        )
        .bind(id)
        .fetch_one(&pool)
        .await);
        // Production purge must commit, not Drop; exact TX below is authoritative.
        if exists {
            let mut tx = db(pool.begin().await);
            ok(purge_tenant(&mut tx, &tenant(id)).await);
            db(
                sqlx::query("DELETE FROM platform_catalog.tenants WHERE id=$1")
                    .bind(id)
                    .execute(&mut *tx)
                    .await,
            );
            db(tx.commit().await);
        }
    }
    ok(repo.delete(&JobOwner::Platform, &jg).await);
    for (id, enabled, requested, next) in &seed {
        db(sqlx::query("UPDATE platform_kernel.flare_jobs SET enabled=$2,run_requested=$3,next_run_at=$4 WHERE id=$1")
            .bind(id).bind(enabled).bind(requested).bind(next).execute(&pool).await);
    }
    let restored: Vec<(String, bool, bool, i64)> = db(sqlx::query_as(
        "SELECT id,enabled,run_requested,next_run_at FROM platform_kernel.flare_jobs ORDER BY id",
    )
    .fetch_all(&pool)
    .await);
    assert!(restored == seed);
    let remaining: i64 = db(sqlx::query_scalar(
        "SELECT count(*) FROM platform_catalog.tenants WHERE id=ANY($1)",
    )
    .bind(&tenants)
    .fetch_one(&pool)
    .await);
    assert!(remaining == 0);
    assert!(
        flare_admin::bootstrap::initial::schema::validate(
            &pool,
            &flare_admin::bootstrap::wire::iam::host().unwrap().catalog
        )
        .await
        .is_ok(),
        "KJPG requires this build's initial model"
    );
    peer.close().await;
    pool.close().await;
    mark(22);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires exact owned initial-model PG18 and separately adopted Kernel parent-fence candidate"]
async fn scheduler_parent_fences_and_cursor_public_only_postgres() {
    assert!(
        tokio::time::timeout(Duration::from_secs(115), run())
            .await
            .is_ok(),
        "KJPG whole method exceeded fixed115s; no test budget expansion"
    );
}
