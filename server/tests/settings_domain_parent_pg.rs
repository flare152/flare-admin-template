//! Candidate: real owner Writers + real Catalog parent helper. No DDL/migrate or service here.
//! Two separate ignored methods: basic has the initial-model epoch and an orphan-row epoch (the
//! model has no cross-context foreign key); cancel is initial-model only.
//! This test composition does not prove private root factories or HTTP authorization.
use async_trait::async_trait;
use flare_admin_iam::api::{AppMode, Deployment, DomainBinding};
use flare_admin_iam::api::{Writer as DomainWriter, login_domains::Postgres as DomainRead};
use flare_admin_iam::api::{
    login_domains::CommandHandler as DomainCommands, login_domains::QueryHandler as DomainQueries,
};
use flare_admin_kernel::api::{Error, fault::FaultKind};
use flare_admin_settings::api::{
    CommandHandler as SettingsCommands, Overrides, Postgres as SettingsRead,
    QueryHandler as SettingsQueries, Writer as SettingsWriter,
};
use flare_admin_tenancy::api::{TenantParentError, tenant_parent};
use serde_json::{Value, json};
use sqlx::{
    Executor, PgConnection, PgPool, Postgres, Row, Transaction,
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
use tokio::{
    sync::Mutex,
    task::JoinHandle,
    time::{Instant, sleep, timeout, timeout_at},
};

type Checked<T> = Result<T, &'static str>;
fn need(ok: bool, id: &'static str) -> Checked<()> {
    if ok { Ok(()) } else { Err(id) }
}
fn checked<T, E>(v: Result<T, E>, id: &'static str) -> Checked<T> {
    v.map_err(|_| id)
}
fn mark(id: &'static str) {
    println!("{id} PASS");
}
fn no_port<T>(v: Result<T, Error>) -> Checked<()> {
    need(
        matches!(v,Err(Error::Business(ref f)) if matches!(f.kind,FaultKind::Unavailable)
        && f.message_key=="error.service.unavailable"),
        "SAD_MISSING_PORT_SHAPE",
    )
}
struct Fixture {
    nonce: String,
    lane: String,
    ids: Vec<String>,
    entry: String,
    signal: i64,
    fault_signal: i64,
    pause: i64,
}
impl Fixture {
    fn new(owner: &str, epoch: &str) -> Checked<Self> {
        let body = owner.strip_prefix("codex-r4-context:").ok_or("SAD_OWNER")?;
        let (nonce, lane) = body.split_once(':').ok_or("SAD_OWNER")?;
        need(
            nonce.len() == 16
                && nonce
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                && matches!(lane, "sad_basic" | "sad_cancel"),
            "SAD_NONCE_LANE",
        )?;
        // Each epoch seeds its own parent identities, never one an earlier epoch removed.
        let number = nonce
            .bytes()
            .chain(epoch.bytes())
            .fold(0_u64, |a, b| a.wrapping_mul(131).wrapping_add(u64::from(b)))
            % 10_000_000_000_000_000;
        Ok(Self {
            nonce: nonce.into(),
            lane: lane.into(),
            ids: (61..=66).map(|n| format!("{n}{number:016}")).collect(),
            entry: format!("entry-{nonce}.localhost"),
            signal: -4_830_310_001,
            fault_signal: -4_830_310_003,
            pause: -4_830_310_002,
        })
    }
    fn code(&self, i: usize) -> String {
        format!("sad_{}_{}_{}", self.lane, self.nonce, i)
    }
    fn host(&self, label: &str) -> String {
        format!("{label}-{}.localhost", self.nonce)
    }
    fn binding(&self, i: usize, label: &str) -> DomainBinding {
        DomainBinding {
            hostname: self.host(label),
            tenant_id: self.ids[i].clone(),
        }
    }
    fn deployment(&self) -> Deployment {
        Deployment {
            mode: AppMode::Multi,
            default_tenant_code: self.code(0),
            entry_hosts: vec![self.entry.clone()],
        }
    }
}
fn connect_options(url: &str, f: &Fixture) -> Checked<PgConnectOptions> {
    let o = checked(PgConnectOptions::from_str(url), "SAD_URL")?;
    need(
        o.get_socket().is_none()
            && o.get_host() == "127.0.0.1"
            && o.get_port() == 19886
            && o.get_database() == Some(format!("codex_context_{}_{}", f.lane, f.nonce).as_str())
            && o.get_username() == format!("ctx_{}_rt_{}", f.lane, f.nonce),
        "SAD_ENDPOINT",
    )?;
    Ok(o.options([("search_path", "public")]))
}
async fn pool(url: &str, f: &Fixture, label: &str, isolation: Option<&str>) -> Checked<PgPool> {
    let mut o = connect_options(url, f)?;
    if let Some(level) = isolation {
        o = o.options([("default_transaction_isolation", level)]);
    }
    let user = o.get_username().to_owned();
    let app = format!("codex_sad_{}_{}", f.nonce, label);
    checked(
        PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(5))
            .after_connect(move |c, _| {
                let user = user.clone();
                let app = app.clone();
                Box::pin(async move {
                    sqlx::query(
                        "SELECT pg_catalog.set_config('application_name',$1,false),\
              pg_catalog.set_config('statement_timeout','10s',false),\
              pg_catalog.set_config('codex.sad_observe','off',false)",
                    )
                    .bind(app)
                    .execute(&mut *c)
                    .await?;
                    let actual: String = sqlx::query_scalar("SELECT current_user::text")
                        .fetch_one(c)
                        .await?;
                    if actual != user {
                        return Err(sqlx::Error::Protocol("SAD_RUNTIME_IDENTITY".into()));
                    }
                    Ok(())
                })
            })
            .connect_with(o)
            .await,
        "SAD_CONNECT",
    )
}
async fn guard(p: &PgPool, f: &Fixture, owner: &str, epoch: &str) -> Checked<()> {
    let r=checked(sqlx::query("SELECT current_database() AS db,current_user::text AS who,\
      current_setting('search_path') AS path,current_setting('server_version_num')::int AS version,\
      shobj_description(d.oid,'pg_database') AS comment,r.rolsuper,r.rolcreatedb,r.rolcreaterole,\
      r.rolreplication,r.rolbypassrls,pg_has_role(current_user,'platform_api','MEMBER') AS api,\
      pg_has_role(current_user,'platform_worker','MEMBER') AS worker,\
      pg_has_role(current_user,'platform_migrate','MEMBER') AS migrate \
      FROM pg_database d JOIN pg_roles r ON r.rolname=current_user WHERE d.datname=current_database()")
        .fetch_one(p).await,"SAD_IDENTITY")?;
    need(
        r.get::<String, _>("db") == format!("codex_context_{}_{}", f.lane, f.nonce)
            && r.get::<String, _>("who") == format!("ctx_{}_rt_{}", f.lane, f.nonce)
            && r.get::<String, _>("path") == "public"
            && (180000..190000).contains(&r.get::<i32, _>("version"))
            && r.get::<Option<String>, _>("comment").as_deref() == Some(owner)
            && [
                "rolsuper",
                "rolcreatedb",
                "rolcreaterole",
                "rolreplication",
                "rolbypassrls",
                "migrate",
            ]
            .iter()
            .all(|n| !r.get::<bool, _>(*n))
            && r.get::<bool, _>("api")
            && r.get::<bool, _>("worker"),
        "SAD_IDENTITY_SHAPE",
    )?;
    let actual: String = checked(
        sqlx::query_scalar(
            "SELECT epoch FROM codex_sad_fixture.epoch WHERE singleton AND owner=$1",
        )
        .bind(owner)
        .fetch_one(p)
        .await,
        "SAD_EPOCH",
    )?;
    need(actual == epoch, "SAD_EPOCH_SHAPE")?;
    // The database is this build's initial model, installed by the initializer.
    checked(
        flare_admin::bootstrap::initial::schema::validate(
            p,
            &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
        )
        .await,
        "SAD_INITIAL_MODEL",
    )
}
#[derive(Default)]
struct RealGuard {
    trace: Mutex<Vec<String>>,
    pause: Option<(String, i64)>,
    observe: bool,
}
impl RealGuard {
    async fn lock(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        id: &str,
    ) -> Result<(), TenantParentError> {
        tenant_parent::lock_existing_tenant(tx, id).await?;
        self.trace.lock().await.push(id.to_owned());
        if self.observe {
            sqlx::query("SELECT pg_catalog.set_config('codex.sad_observe','on',true),\
              pg_catalog.set_config('codex.sad_guard_stamp',pg_backend_pid()::text||':'||txid_current()::text,true)")
                .execute(&mut **tx).await.map_err(|_|TenantParentError::Unavailable)?;
        }
        if let Some((target, key)) = &self.pause
            && target == id
        {
            sqlx::query("SELECT pg_advisory_xact_lock($1)")
                .bind(key)
                .execute(&mut **tx)
                .await
                .map_err(|_| TenantParentError::Unavailable)?;
        }
        Ok(())
    }
}
#[async_trait]
impl flare_admin_settings::api::TenantParentGuard for RealGuard {
    async fn lock_existing_parent(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        id: &str,
    ) -> Result<(), Error> {
        self.lock(tx, id).await.map_err(|e| match e {
            TenantParentError::Missing => Error::NotFound,
            TenantParentError::NotReadCommitted => {
                Error::bad("settings parent guard requires READ COMMITTED")
            }
            TenantParentError::Unavailable => Error::Unavailable,
        })
    }
}
#[async_trait]
impl flare_admin_iam::api::TenantParentGuard for RealGuard {
    async fn lock_existing_parent(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        id: &str,
    ) -> Result<(), Error> {
        self.lock(tx, id).await.map_err(|e| match e {
            TenantParentError::Missing => Error::bad("error.record.referenced"),
            TenantParentError::NotReadCommitted => {
                Error::bad("login domain parent guard requires READ COMMITTED")
            }
            TenantParentError::Unavailable => Error::Unavailable,
        })
    }
}
fn settings(p: &PgPool, g: Arc<RealGuard>) -> SettingsCommands<SettingsWriter> {
    SettingsCommands(SettingsWriter::new(p.clone()).with_tenant_parent_guard(g))
}
fn domains(p: &PgPool, g: Arc<RealGuard>) -> DomainCommands<DomainWriter> {
    DomainCommands(DomainWriter::new(p.clone()).with_tenant_parent_guard(g))
}
async fn pid(p: &PgPool) -> Checked<i32> {
    checked(
        sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(p)
            .await,
        "SAD_PID",
    )
}
async fn image<'e, E: Executor<'e, Database = Postgres>>(e: E) -> Checked<Value> {
    checked(sqlx::query_scalar("SELECT jsonb_build_object(\
      'settings',(SELECT coalesce(jsonb_agg(to_jsonb(s) ORDER BY scope),'[]') FROM platform_kernel.flare_settings s),\
      'domains',(SELECT coalesce(jsonb_agg(to_jsonb(d) ORDER BY hostname),'[]') FROM platform_iam.flare_login_domains d))")
        .fetch_one(e).await,"SAD_IMAGE")
}
async fn unrelated<'e, E: Executor<'e, Database = Postgres>>(e: E, f: &Fixture) -> Checked<Value> {
    checked(sqlx::query_scalar("SELECT jsonb_build_object(\
      'parents',(SELECT coalesce(jsonb_agg(to_jsonb(t) ORDER BY id),'[]') FROM platform_catalog.tenants t WHERE NOT(id=ANY($1))),\
      'settings',(SELECT coalesce(jsonb_agg(to_jsonb(s) ORDER BY scope),'[]') FROM platform_kernel.flare_settings s WHERE scope<>'global' AND NOT(tenant_id=ANY($1))))")
        .bind(&f.ids).fetch_one(e).await,"SAD_UNRELATED")
}
async fn seed(p: &PgPool, f: &Fixture) -> Checked<()> {
    for i in 0..5 {
        checked(
            sqlx::query(
                "INSERT INTO platform_catalog.tenants(id,code,name,is_active) VALUES($1,$2,$3,$4)",
            )
            .bind(&f.ids[i])
            .bind(f.code(i))
            .bind(format!("SAD owned {i}"))
            .bind(i != 3)
            .execute(p)
            .await,
            "SAD_SEED_PARENT",
        )?;
    }
    Ok(())
}
struct Task<T>(JoinHandle<T>);
impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}
async fn wait_blocked(c: &mut PgConnection, who: i32, by: i32) -> Checked<()> {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        checked(
            sqlx::query("SELECT pg_stat_clear_snapshot()")
                .execute(&mut *c)
                .await,
            "SAD_CLEAR_SNAPSHOT",
        )?;
        let yes: bool = checked(
            sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE pid=$1 \
          AND wait_event_type='Lock' AND $2=ANY(pg_blocking_pids(pid)))",
            )
            .bind(who)
            .bind(by)
            .fetch_one(&mut *c)
            .await,
            "SAD_WAIT_QUERY",
        )?;
        if yes {
            return Ok(());
        }
        need(Instant::now() < deadline, "SAD_WAIT_NOT_OBSERVED")?;
        sleep(Duration::from_millis(10)).await;
    }
}
async fn signal<'e, E: Executor<'e, Database = Postgres>>(
    e: E,
    who: i32,
    key: i64,
) -> Checked<bool> {
    checked(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_locks WHERE pid=$1 AND locktype='advisory' \
      AND granted AND classid=(($2::bigint>>32)&4294967295)::oid AND objid=($2::bigint&4294967295)::oid AND objsubid=1)")
        .bind(who).bind(key).fetch_one(e).await,"SAD_SIGNAL")
}
async fn stop<T>(task: &mut Task<T>) -> Checked<()> {
    if task.0.is_finished() {
        return Ok(());
    }
    task.0.abort();
    let _ = timeout(Duration::from_secs(3), &mut task.0)
        .await
        .map_err(|_| "SAD_FINALLY_REAP")?;
    Ok(())
}
async fn domain_phase(
    work: &PgPool,
    peer: &PgPool,
    observer: &PgPool,
    f: &Fixture,
    outside: bool,
) -> Checked<()> {
    checked(
        domains(peer, Arc::new(RealGuard::default()))
            .replace_domains(vec![f.binding(0, "old")], &f.deployment())
            .await,
        "SAD_PHASE_SEED",
    )?;
    let pause = Arc::new(RealGuard {
        pause: Some((f.ids[1].clone(), f.pause)),
        ..Default::default()
    });
    let who = pid(work).await?;
    let mut c = checked(observer.acquire().await, "SAD_CONTROL_ACQUIRE")?;
    let by: i32 = checked(
        sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *c)
            .await,
        "SAD_CONTROL_PID",
    )?;
    checked(
        sqlx::query("SELECT pg_advisory_lock($1)")
            .bind(f.pause)
            .execute(&mut *c)
            .await,
        "SAD_CONTROL_LOCK",
    )?;
    let cmd = domains(work, pause.clone());
    let input = vec![f.binding(1, "first")];
    let deployment = f.deployment();
    let mut task = Task(tokio::spawn(async move {
        cmd.replace_domains(input, &deployment).await
    }));
    let mut joined = false;
    let result:Checked<()>=async{
        wait_blocked(&mut c,who,by).await?;
        need(*pause.trace.lock().await==vec![f.ids[0].clone(),f.ids[1].clone()],"SAD_SORTED_PARENT_TRACE")?;
        let replacement=if outside{vec![f.binding(2,"peer")]}else{vec![f.binding(1,"peer")]};
        checked(domains(peer,Arc::new(RealGuard::default())).replace_domains(replacement,&f.deployment()).await,"SAD_REAL_SECOND_WRITER")?;
        let before=image(peer).await?;
        checked(sqlx::query("SELECT pg_advisory_unlock($1)").bind(f.pause).execute(&mut *c).await,"SAD_PHASE_UNLOCK")?;
        let outcome=timeout(Duration::from_secs(3),&mut task.0).await.map_err(|_|"SAD_PHASE_JOIN_TIMEOUT")?
            .map_err(|_|"SAD_PHASE_JOIN")?;joined=true;
        if outside{
            need(matches!(outcome,Err(Error::Conflict(ref text)) if text=="登录域名配置引用的租户已变更，请重新提交"),"SAD_PHASE_FIXED_CONFLICT")?;
            need(image(peer).await?==before,"SAD_PHASE_CONFLICT_IMAGE")?;
            need(!pause.trace.lock().await.contains(&f.ids[2]),"SAD_PHASE_NO_LATE_PARENT")?;
        }else{
            checked(outcome,"SAD_WITHIN_SET_SUCCESS")?;
            let actual=DomainQueries(DomainRead{pool:peer.clone()}).domains().await.map_err(|_|"SAD_PHASE_READ")?;
            need(serde_json::to_value(actual).map_err(|_|"SAD_JSON")?==
                serde_json::to_value(vec![f.binding(1,"first")]).map_err(|_|"SAD_JSON")?,"SAD_PHASE_LAST_WRITER")?;
        }
        Ok(())
    }.await;
    let unlock = checked(
        sqlx::query("SELECT pg_advisory_unlock_all()")
            .execute(&mut *c)
            .await,
        "SAD_PHASE_FINALLY_UNLOCK",
    );
    let reap = if joined {
        Ok(())
    } else {
        stop(&mut task).await
    };
    result?;
    unlock?;
    reap
}

async fn parent_wait(
    work: &PgPool,
    peer: &PgPool,
    observer: &PgPool,
    f: &Fixture,
    domain: bool,
    delete: bool,
) -> Checked<()> {
    if domain {
        checked(
            domains(work, Arc::new(RealGuard::default()))
                .replace_domains(
                    vec![f.binding(0, "old-a"), f.binding(1, "old-b")],
                    &f.deployment(),
                )
                .await,
            "SAD_OLD_SEED",
        )?;
    }
    let index = if domain {
        1
    } else if delete {
        4
    } else {
        0
    };
    let mut blocker = checked(peer.begin().await, "SAD_BLOCK_BEGIN")?;
    let by: i32 = checked(
        sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *blocker)
            .await,
        "SAD_BLOCK_PID",
    )?;
    checked(
        sqlx::query("SELECT id FROM platform_catalog.tenants WHERE id=$1 FOR UPDATE")
            .bind(&f.ids[index])
            .fetch_one(&mut *blocker)
            .await,
        "SAD_PARENT_BLOCK",
    )?;
    if delete {
        checked(
            sqlx::query("DELETE FROM platform_catalog.tenants WHERE id=$1")
                .bind(&f.ids[index])
                .execute(&mut *blocker)
                .await,
            "SAD_DELETE_PARENT",
        )?;
    }
    let who = pid(work).await?;
    let g = Arc::new(RealGuard::default());
    let mut c = checked(observer.acquire().await, "SAD_OBSERVER_ACQUIRE")?;
    let mut task = if domain {
        let cmd = domains(work, g.clone());
        let input = vec![f.binding(2, "replacement")];
        let deployment = f.deployment();
        Task(tokio::spawn(async move {
            cmd.replace_domains(input, &deployment).await
        }))
    } else {
        let cmd = settings(work, g.clone());
        let id = f.ids[index].clone();
        let revision = if delete { 0 } else { 1 };
        Task(tokio::spawn(async move {
            cmd.save(Some(id), Overrides::default(), revision).await
        }))
    };
    let mut joined = false;
    let result:Checked<()>=async{
        wait_blocked(&mut c,who,by).await?;
        let rel=if domain{"platform_iam.flare_login_domains"}else{"platform_kernel.flare_settings"};
        let early:bool=checked(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_locks WHERE pid=$1 AND relation=$2::regclass \
            AND mode IN ('RowExclusiveLock','ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock'))")
            .bind(who).bind(rel).fetch_one(&mut *c).await,"SAD_EARLY_CHILD_QUERY")?;
        need(!early,"SAD_CHILD_BEFORE_PARENT")?;
        Ok(())
    }.await;
    let release = if delete {
        checked(blocker.commit().await, "SAD_PARENT_DELETE_COMMIT")
    } else {
        checked(blocker.rollback().await, "SAD_BLOCK_ROLLBACK")
    };
    let completion: Checked<()> = async {
        let actual = timeout(Duration::from_secs(3), &mut task.0)
            .await
            .map_err(|_| "SAD_PARENT_JOIN_TIMEOUT")?
            .map_err(|_| "SAD_PARENT_JOIN")?;
        joined = true;
        if delete {
            need(
                matches!(actual, Err(Error::NotFound)),
                "SAD_DELETE_WON_SHAPE",
            )?;
        } else {
            checked(actual, "SAD_AFTER_PARENT_WRITE")?;
        }
        if domain {
            need(
                *g.trace.lock().await == vec![f.ids[0].clone(), f.ids[1].clone(), f.ids[2].clone()],
                "SAD_OLD_NEW_SORTED",
            )?;
        }
        Ok(())
    }
    .await;
    let reap = if joined {
        Ok(())
    } else {
        stop(&mut task).await
    };
    result?;
    release?;
    completion?;
    reap
}
async fn fault_case(work: &PgPool, observer: &PgPool, f: &Fixture) -> Checked<()> {
    checked(
        domains(work, Arc::new(RealGuard::default()))
            .replace_domains(vec![f.binding(0, "before-fault")], &f.deployment())
            .await,
        "SAD_FAULT_SEED",
    )?;
    let before = image(observer).await?;
    let who = pid(work).await?;
    let g = Arc::new(RealGuard {
        observe: true,
        ..Default::default()
    });
    let result = domains(work, g)
        .replace_domains(
            vec![f.binding(1, "insert-before-fault"), f.binding(2, "fault")],
            &f.deployment(),
        )
        .await;
    let observed =
        signal(observer, who, f.signal).await? && signal(observer, who, f.fault_signal).await?;
    let unchanged = image(observer).await? == before;
    let mut c = checked(work.acquire().await, "SAD_FAULT_REACQUIRE")?;
    let unlocked = checked(
        sqlx::query("SELECT pg_advisory_unlock_all()")
            .execute(&mut *c)
            .await,
        "SAD_FAULT_UNLOCK",
    );
    need(
        matches!(result, Err(Error::Unavailable)),
        "SAD_REAL_FAULT_SHAPE",
    )?;
    need(observed && unchanged, "SAD_REAL_POST_DELETE_INSERT_FAULT")?;
    unlocked.map(|_| ())
}
async fn basic_cases(
    work: &PgPool,
    peer: &PgPool,
    observer: &PgPool,
    f: &Fixture,
    epoch: &str,
) -> Checked<()> {
    if epoch == "fk_removed_fixture" {
        let before = image(peer).await?;
        checked(
            sqlx::query(
                "INSERT INTO platform_iam.flare_login_domains(hostname,tenant_id) VALUES($1,$2)",
            )
            .bind(f.host("orphan"))
            .bind(&f.ids[5])
            .execute(peer)
            .await,
            "SAD_OWNED_ORPHAN_FIXTURE",
        )?;
        let old = image(peer).await?;
        need(
            matches!(
                domains(work, Arc::new(RealGuard::default()))
                    .replace_domains(Vec::new(), &f.deployment())
                    .await,
                Err(Error::Validation(_))
            ),
            "SAD_OLD_MISSING_CLOSED",
        )?;
        need(image(peer).await? == old, "SAD_OLD_MISSING_UNCHANGED")?;
        checked(
            sqlx::query(
                "DELETE FROM platform_iam.flare_login_domains WHERE hostname=$1 AND tenant_id=$2",
            )
            .bind(f.host("orphan"))
            .bind(&f.ids[5])
            .execute(peer)
            .await,
            "SAD_REMOVE_EXACT_ORPHAN",
        )?;
        need(image(peer).await? == before, "SAD_ORPHAN_EXACT_RESTORE")?;
        mark("SADPG010");
        parent_wait(work, peer, observer, f, false, true).await?;
        let count: i64 = checked(
            sqlx::query_scalar(
                "SELECT count(*) FROM platform_kernel.flare_settings WHERE tenant_id=$1",
            )
            .bind(&f.ids[4])
            .fetch_one(peer)
            .await,
            "SAD_NOFK_ORPHAN_READ",
        )?;
        need(count == 0, "SAD_NOFK_DELETE_NO_CHILD")?;
        mark("SADPG006");
        println!("SAD_NOFK_COMPLETE");
        return Ok(());
    }
    mark("SADPG001");
    let acquired = Arc::new(AtomicUsize::new(0));
    let observed = acquired.clone();
    let closed = PgPoolOptions::new()
        .max_connections(1)
        .before_acquire(move |_, _| {
            observed.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(true) })
        })
        .connect_lazy_with(connect_options(
            &std::env::var("PLATFORM_CONTEXT_TEST_DATABASE_URL").map_err(|_| "SAD_ENV")?,
            f,
        )?);
    closed.close().await;
    no_port(
        SettingsCommands(SettingsWriter::new(closed.clone()))
            .save(None, Overrides::default(), 0)
            .await,
    )?;
    no_port(
        DomainCommands(DomainWriter::new(closed))
            .replace_domains(Vec::new(), &f.deployment())
            .await,
    )?;
    need(
        acquired.load(Ordering::SeqCst) == 0,
        "SAD_MISSING_PORT_HOOK_NOT_REACHED",
    )?;
    mark("SADPG002");

    let g = Arc::new(RealGuard::default());
    let q = SettingsQueries::new(
        SettingsRead { pool: work.clone() },
        flare_admin_settings::api::SettingsDefaults {
            site_name: "SAD host".into(),
            site_name_i18n: Default::default(),
            login_title: "SAD sign-in".into(),
            login_title_i18n: Default::default(),
            login_description: "SAD".into(),
            login_description_i18n: Default::default(),
            captcha_enabled: false,
        },
    );
    let global = q.get(None).await.map_err(|_| "SAD_GLOBAL_BEFORE")?;
    checked(
        settings(work, g.clone())
            .save(
                None,
                Overrides {
                    captcha_enabled: Some(true),
                    site_name: Some("SAD global".into()),
                    ..Default::default()
                },
                global.revision,
            )
            .await,
        "SAD_GLOBAL_SAVE",
    )?;
    need(
        g.trace.lock().await.is_empty(),
        "SAD_GLOBAL_PARENT_NOT_CALLED",
    )?;
    let global = q.get(None).await.map_err(|_| "SAD_GLOBAL_READ")?;
    need(
        global.effective.captcha_enabled && global.effective.site_name == "SAD global",
        "SAD_GLOBAL_VALUE",
    )?;
    need(
        matches!(
            settings(work, g.clone())
                .save(Some("*".into()), Overrides::default(), 0)
                .await,
            Err(Error::Validation(_))
        ),
        "SAD_WILDCARD_NOT_GLOBAL",
    )?;
    mark("SADPG003");

    for i in [0, 1, 3] {
        checked(
            settings(work, Arc::new(RealGuard::default()))
                .save(
                    Some(f.ids[i].clone()),
                    Overrides {
                        captcha_enabled: Some(false),
                        site_name: Some(format!("SAD {i}")),
                        login_title: Some(format!("title {i}")),
                        login_description: Some(format!("description {i}")),
                        site_name_i18n: Some([("en-US".into(), format!("site {i}"))].into()),
                        login_title_i18n: Some([("en-US".into(), format!("title {i}"))].into()),
                        login_description_i18n: Some(
                            [("en-US".into(), format!("description {i}"))].into(),
                        ),
                    },
                    0,
                )
                .await,
            "SAD_TENANT_SAVE",
        )?;
    }
    let a = q
        .get(Some(&f.ids[0]))
        .await
        .map_err(|_| "SAD_TENANT_READ")?;
    need(
        a.revision == 1
            && a.inherited.captcha_enabled
            && !a.effective.captcha_enabled
            && a.effective.site_name == "SAD 0"
            && a.effective.login_title == "title 0"
            && a.effective.login_description == "description 0"
            && a.effective.site_name_i18n["en-US"] == "site 0"
            && a.effective.login_title_i18n["en-US"] == "title 0"
            && a.effective.login_description_i18n["en-US"] == "description 0",
        "SAD_ALL_FIELDS",
    )?;
    need(
        matches!(
            settings(work, Arc::new(RealGuard::default()))
                .save(Some(f.ids[0].clone()), Overrides::default(), 0)
                .await,
            Err(Error::Conflict(_))
        ),
        "SAD_CAS_STALE",
    )?;
    need(
        matches!(
            settings(work, Arc::new(RealGuard::default()))
                .save(Some(f.ids[5].clone()), Overrides::default(), 0)
                .await,
            Err(Error::NotFound)
        ),
        "SAD_UNKNOWN_PARENT",
    )?;
    mark("SADPG004");
    parent_wait(work, peer, observer, f, false, false).await?;
    mark("SADPG005");
    parent_wait(work, peer, observer, f, false, true).await?;
    let none: i64 = checked(
        sqlx::query_scalar(
            "SELECT count(*) FROM platform_kernel.flare_settings WHERE tenant_id=$1",
        )
        .bind(&f.ids[4])
        .fetch_one(peer)
        .await,
        "SAD_FORMAL_DELETE_NO_CHILD",
    )?;
    need(none == 0, "SAD_FORMAL_DELETE_NO_CHILD")?;
    println!("SAD_FORMAL_DELETE_WINS");
    parent_wait(work, peer, observer, f, true, false).await?;
    mark("SADPG007");

    let g = Arc::new(RealGuard::default());
    checked(
        domains(work, g.clone())
            .replace_domains(
                vec![
                    f.binding(2, "c"),
                    f.binding(1, "b"),
                    f.binding(0, "a"),
                    f.binding(0, "a-again"),
                ],
                &f.deployment(),
            )
            .await,
        "SAD_REVERSED_INPUT",
    )?;
    need(
        *g.trace.lock().await == vec![f.ids[0].clone(), f.ids[1].clone(), f.ids[2].clone()],
        "SAD_DEDUP_ORDER",
    )?;
    let before = image(peer).await?;
    let duplicate = vec![f.binding(0, "dup"), f.binding(1, "dup")];
    need(
        matches!(
            domains(work, g.clone())
                .replace_domains(duplicate, &f.deployment())
                .await,
            Err(Error::Validation(_))
        ),
        "SAD_DUP_HOST_REJECTED",
    )?;
    let excess = (0..1001)
        .map(|i| f.binding(0, &format!("many-{i}")))
        .collect();
    need(
        matches!(
            domains(work, g.clone())
                .replace_domains(excess, &f.deployment())
                .await,
            Err(Error::Validation(_))
        ),
        "SAD_INPUT_LIMIT",
    )?;
    need(image(peer).await? == before, "SAD_INVALID_INPUT_UNCHANGED")?;
    mark("SADPG008");

    let before = image(peer).await?;
    need(
        matches!(
            domains(work, Arc::new(RealGuard::default()))
                .replace_domains(
                    vec![f.binding(1, "valid"), f.binding(5, "absent")],
                    &f.deployment()
                )
                .await,
            Err(Error::Validation(_))
        ),
        "SAD_NEW_MISSING_SHAPE",
    )?;
    need(image(peer).await? == before, "SAD_NEW_MISSING_ATOMIC")?;
    mark("SADPG009");

    checked(
        domains(work, Arc::new(RealGuard::default()))
            .replace_domains(
                vec![f.binding(0, "dedicated"), f.binding(3, "inactive")],
                &f.deployment(),
            )
            .await,
        "SAD_INACTIVE_CORRECTIVE",
    )?;
    let realms = DomainQueries(DomainRead { pool: work.clone() });
    let dedicated = realms
        .realm(&f.host("dedicated"), &f.deployment())
        .await
        .map_err(|_| "SAD_DEDICATED")?;
    let shared = realms
        .realm(&f.entry, &f.deployment())
        .await
        .map_err(|_| "SAD_SHARED")?;
    need(
        dedicated.tenant_id == f.ids[0]
            && dedicated.dedicated
            && shared.tenant_id == f.ids[0]
            && !shared.dedicated,
        "SAD_REALM_SHAPE",
    )?;
    need(
        matches!(
            realms.realm(&f.host("inactive"), &f.deployment()).await,
            Err(Error::Forbidden)
        ),
        "SAD_INACTIVE_REALM",
    )?;
    need(
        matches!(
            realms
                .realm("sad-unmapped.localhost", &f.deployment())
                .await,
            Err(Error::NotFound)
        ),
        "SAD_UNMAPPED_REALM",
    )?;
    let mut single = f.deployment();
    single.mode = AppMode::Single;
    need(
        matches!(
            domains(work, Arc::new(RealGuard::default()))
                .replace_domains(Vec::new(), &single)
                .await,
            Err(Error::Forbidden)
        ),
        "SAD_SINGLE_REPLACE",
    )?;
    need(
        matches!(
            realms.realm(&f.host("dedicated"), &single).await,
            Err(Error::NotFound)
        ),
        "SAD_SINGLE_REALM",
    )?;
    checked(
        domains(work, Arc::new(RealGuard::default()))
            .replace_domains(Vec::new(), &f.deployment())
            .await,
        "SAD_CLEAR_INACTIVE",
    )?;
    mark("SADPG011");
    domain_phase(work, peer, observer, f, true).await?;
    mark("SADPG012");
    domain_phase(work, peer, observer, f, false).await?;
    mark("SADPG013");

    // Actual whole-directory writers, opposite input order, same parent ordering/serializer.
    let left = domains(work, Arc::new(RealGuard::default()));
    let right = domains(peer, Arc::new(RealGuard::default()));
    let li = vec![f.binding(1, "left-b"), f.binding(0, "left-a")];
    let ri = vec![f.binding(0, "right-a"), f.binding(1, "right-b")];
    let ld = f.deployment();
    let rd = f.deployment();
    let (l, r) = tokio::join!(
        left.replace_domains(li, &ld),
        right.replace_domains(ri, &rd)
    );
    checked(l, "SAD_PARALLEL_LEFT")?;
    checked(r, "SAD_PARALLEL_RIGHT")?;
    mark("SADPG015");
    fault_case(work, observer, f).await?;
    mark("SADPG016");

    // Reuse the peer's fixture connection slot sequentially; at most three max1 pools.
    checked(
        domains(work, Arc::new(RealGuard::default()))
            .replace_domains(Vec::new(), &f.deployment())
            .await,
        "SAD_EMPTY_BEFORE_NONRC",
    )?;
    peer.close().await;
    let url = std::env::var("PLATFORM_CONTEXT_TEST_DATABASE_URL").map_err(|_| "SAD_ENV")?;
    for level in [r"repeatable\ read", "serializable"] {
        let nonrc = pool(&url, f, "nonrc", Some(level)).await?;
        let before = image(observer).await?;
        let result:Checked<()>=async{
            let actual:String=checked(sqlx::query_scalar("SHOW default_transaction_isolation").fetch_one(&nonrc).await,"SAD_NONRC_LEVEL")?;
            need(matches!(actual.as_str(),"repeatable read"|"serializable"),"SAD_NONRC_ACTUAL")?;
            need(matches!(domains(&nonrc,Arc::new(RealGuard::default())).replace_domains(Vec::new(),&f.deployment()).await,
                Err(Error::Validation(ref s)) if s=="login domain replacement requires READ COMMITTED"),"SAD_NONRC_DOMAIN")?;
            need(matches!(settings(&nonrc,Arc::new(RealGuard::default())).save(Some(f.ids[0].clone()),Overrides::default(),2).await,
                Err(Error::Validation(_))),"SAD_NONRC_SETTINGS")?;
            need(image(observer).await?==before,"SAD_NONRC_NO_EFFECT")?;Ok(())
        }.await;
        let close = timeout(Duration::from_secs(5), nonrc.close())
            .await
            .map_err(|_| "SAD_NONRC_CLOSE");
        result?;
        close?;
    }
    mark("SADPG014");
    println!("SAD_FORMAL_COMPLETE");
    Ok(())
}

async fn held_cancel(
    work: &PgPool,
    peer: &PgPool,
    observer: &PgPool,
    f: &Fixture,
    which: u8,
) -> Checked<()> {
    let before = image(observer).await?;
    let old = pid(work).await?;
    let mut blocker = checked(peer.begin().await, "SAD_CANCEL_BEGIN")?;
    let by: i32 = checked(
        sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *blocker)
            .await,
        "SAD_CANCEL_PID",
    )?;
    if which == 2 {
        checked(
            sqlx::query("SELECT pg_advisory_xact_lock(81402902)")
                .execute(&mut *blocker)
                .await,
            "SAD_CANCEL_SERIALIZER",
        )?;
    } else {
        checked(
            sqlx::query("SELECT id FROM platform_catalog.tenants WHERE id=$1 FOR UPDATE")
                .bind(&f.ids[0])
                .fetch_one(&mut *blocker)
                .await,
            "SAD_CANCEL_PARENT",
        )?;
    }
    let mut task = if which == 0 {
        let cmd = settings(work, Arc::new(RealGuard::default()));
        let id = f.ids[0].clone();
        Task(tokio::spawn(async move {
            cmd.save(Some(id), Overrides::default(), 0).await
        }))
    } else {
        let cmd = domains(work, Arc::new(RealGuard::default()));
        let input = vec![f.binding(0, "cancel")];
        let deployment = f.deployment();
        Task(tokio::spawn(async move {
            cmd.replace_domains(input, &deployment).await
        }))
    };
    let mut joined = false;
    let mut attempts = 0_u32;
    let mut pool_timeouts = 0_u32;
    let mut replacement = 0_u32;
    let mut retired = 0_u32;
    let result:Checked<()>=async{
        wait_blocked(&mut blocker,old,by).await?;
        task.0.abort();
        let outcome=timeout(Duration::from_secs(3),&mut task.0).await.map_err(|_|"SAD_CANCEL_REAP")?;
        joined=true;
        need(matches!(outcome,Err(ref e) if e.is_cancelled()),"SAD_CANCEL_JOIN")?;
        // Keep the original blocker held throughout recovery. Fixture statement=10s,
        // acquire=5s; total15s and <=3 PoolTimedOut-only attempts, never replay a write.
        let deadline=Instant::now()+Duration::from_secs(15);
        let mut connection=loop{
            need(attempts<3,"SAD_CANCEL_ATTEMPT_CAP")?;attempts+=1;
            match timeout_at(deadline,work.acquire()).await{
                Ok(Ok(c))=>break c,
                Ok(Err(sqlx::Error::PoolTimedOut))=>{
                    pool_timeouts+=1;
                    need(attempts<3&&Instant::now()<deadline,"SAD_CANCEL_POOL_TIMEOUT")?;
                },
                Ok(Err(_))=>return Err("SAD_CANCEL_OTHER_ACQUIRE"),
                Err(_)=>return Err("SAD_CANCEL_RECOVERY_DEADLINE"),
            }
        };
        let fresh:i32=timeout_at(deadline,sqlx::query_scalar("SELECT pg_backend_pid()").fetch_one(&mut *connection))
            .await.map_err(|_|"SAD_CANCEL_PING_DEADLINE")?.map_err(|_|"SAD_CANCEL_PING")?;
        replacement=u32::from(fresh!=old);
        loop{
            timeout_at(deadline,sqlx::query("SELECT pg_stat_clear_snapshot()").execute(&mut *blocker))
                .await.map_err(|_|"SAD_CANCEL_OBSERVE_DEADLINE")?.map_err(|_|"SAD_CANCEL_CLEAR")?;
            let state:(bool,bool,bool)=timeout_at(deadline,sqlx::query_as(
                "SELECT NOT EXISTS(SELECT 1 FROM pg_stat_activity WHERE pid=$1),\
                 EXISTS(SELECT 1 FROM pg_stat_activity WHERE pid=$1 AND state='idle' AND xact_start IS NULL),\
                 EXISTS(SELECT 1 FROM pg_locks WHERE pid=$1 AND NOT granted)")
                    .bind(old).fetch_one(&mut *blocker))
                .await.map_err(|_|"SAD_CANCEL_OBSERVE_DEADLINE")?.map_err(|_|"SAD_CANCEL_OBSERVE")?;
            if (state.0||state.1)&&!state.2{retired=1;break;}
            need(Instant::now()<deadline,"SAD_CANCEL_OLD_PID_RETAINED")?;
            sleep(Duration::from_millis(10)).await;
        }
        drop(connection);
        need(image(observer).await?==before,"SAD_CANCEL_SOURCE_UNCHANGED")?;
        Ok(())
    }.await;
    println!(
        "SAD_CANCEL_COUNTS phase={which} acquire_attempts={attempts} pool_timeouts={pool_timeouts} replacement={replacement} old_pid_retired={retired}"
    );
    let release = checked(blocker.rollback().await, "SAD_CANCEL_RELEASE");
    let reap = if joined {
        Ok(())
    } else {
        stop(&mut task).await
    };
    result?;
    release?;
    reap
}
async fn cleanup(p: &PgPool, f: &Fixture, original: &Value, baseline: &Value) -> Checked<()> {
    checked(
        sqlx::query("SELECT pg_advisory_unlock_all()")
            .execute(p)
            .await,
        "SAD_CLEAN_UNLOCK",
    )?;
    // Exact owned orphan correction is fixture cleanup, never a production fallback.
    checked(
        sqlx::query(
            "DELETE FROM platform_iam.flare_login_domains WHERE hostname=$1 AND tenant_id=$2",
        )
        .bind(f.host("orphan"))
        .bind(&f.ids[5])
        .execute(p)
        .await,
        "SAD_CLEAN_ORPHAN",
    )?;
    let initial: Vec<DomainBinding> =
        serde_json::from_value(original["domains"].clone()).map_err(|_| "SAD_CLEAN_DECODE")?;
    checked(
        domains(p, Arc::new(RealGuard::default()))
            .replace_domains(initial, &f.deployment())
            .await,
        "SAD_CLEAN_DOMAINS",
    )?;
    checked(
        sqlx::query("DELETE FROM platform_kernel.flare_settings WHERE tenant_id=ANY($1)")
            .bind(&f.ids)
            .execute(p)
            .await,
        "SAD_CLEAN_SETTINGS",
    )?;
    let global = original["settings"]
        .as_array()
        .ok_or("SAD_CLEAN_ARRAY")?
        .iter()
        .find(|r| r["scope"] == "global");
    match global {
        Some(row) => {
            checked(sqlx::query("INSERT INTO platform_kernel.flare_settings(scope,tenant_id,values,revision,updated_at)\
                VALUES('global',NULL,$1,$2,$3) ON CONFLICT(scope) DO UPDATE SET values=EXCLUDED.values,revision=EXCLUDED.revision,updated_at=EXCLUDED.updated_at")
                .bind(&row["values"]).bind(row["revision"].as_i64().ok_or("SAD_CLEAN_REVISION")?)
                .bind(row["updated_at"].as_i64().ok_or("SAD_CLEAN_TIMESTAMP")?).execute(p).await,"SAD_CLEAN_GLOBAL")?;
        }
        None => {
            checked(sqlx::query("DELETE FROM platform_kernel.flare_settings WHERE scope='global' AND tenant_id IS NULL")
                .execute(p).await,"SAD_CLEAN_ABSENT_GLOBAL")?;
        }
    }
    checked(
        sqlx::query("DELETE FROM platform_catalog.tenants WHERE id=ANY($1) AND code=ANY($2)")
            .bind(&f.ids)
            .bind((0..5).map(|i| f.code(i)).collect::<Vec<_>>())
            .execute(p)
            .await,
        "SAD_CLEAN_PARENTS",
    )?;
    need(
        image(p).await? == *original,
        "SAD_FULL_SETTINGS_DIRECTORY_RESTORE",
    )?;
    need(
        unrelated(p, f).await? == *baseline,
        "SAD_UNRELATED_FULL_ROWS",
    )?;
    let n: i64 = checked(
        sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM platform_catalog.tenants WHERE id=ANY($1))\
        +(SELECT count(*) FROM platform_kernel.flare_settings WHERE tenant_id=ANY($1))\
        +(SELECT count(*) FROM platform_iam.flare_login_domains WHERE tenant_id=ANY($1))",
        )
        .bind(&f.ids)
        .fetch_one(p)
        .await,
        "SAD_OWNED_ZERO",
    )?;
    need(n == 0, "SAD_OWNED_ZERO")?;
    println!(
        "SAD_RESTORATION {}",
        serde_json::to_string(&json!({
            "owned_parent_settings_domains_zero":true,"full_settings_domains_restored":true,
            "unowned_rows_unchanged":true
        }))
        .map_err(|_| "SAD_RESTORATION_JSON")?
    );
    Ok(())
}
async fn run(cancel: bool) -> Checked<()> {
    let url = std::env::var("PLATFORM_CONTEXT_TEST_DATABASE_URL").map_err(|_| "SAD_URL_ENV")?;
    let owner =
        std::env::var("PLATFORM_CONTEXT_TEST_DATABASE_OWNER").map_err(|_| "SAD_OWNER_ENV")?;
    let epoch = std::env::var("PLATFORM_CONTEXT_TEST_EPOCH").map_err(|_| "SAD_EPOCH_ENV")?;
    let f = Fixture::new(&owner, &epoch)?;
    need(
        (cancel && f.lane == "sad_cancel" && epoch == "initial")
            || (!cancel
                && f.lane == "sad_basic"
                && matches!(epoch.as_str(), "initial" | "fk_removed_fixture")),
        "SAD_LANE_EPOCH",
    )?;
    let work = pool(&url, &f, "work", None).await?;
    let peer = match pool(&url, &f, "peer", None).await {
        Ok(p) => p,
        Err(e) => {
            let _ = timeout(Duration::from_secs(5), work.close()).await;
            return Err(e);
        }
    };
    let observer = match pool(&url, &f, "observer", None).await {
        Ok(p) => p,
        Err(e) => {
            let _ = timeout(Duration::from_secs(5), work.close()).await;
            let _ = timeout(Duration::from_secs(5), peer.close()).await;
            return Err(e);
        }
    };
    let mut originals: Option<(Value, Value)> = None;
    let result: Checked<()> = async {
        guard(&work, &f, &owner, &epoch).await?;
        guard(&peer, &f, &owner, &epoch).await?;
        guard(&observer, &f, &owner, &epoch).await?;
        let before = image(&observer).await?;
        let unowned = unrelated(&observer, &f).await?;
        let collision: i64 = checked(
            sqlx::query_scalar("SELECT count(*) FROM platform_catalog.tenants WHERE id=ANY($1)")
                .bind(&f.ids)
                .fetch_one(&observer)
                .await,
            "SAD_COLLISION",
        )?;
        need(collision == 0, "SAD_COLLISION")?;
        originals = Some((before, unowned));
        seed(&work, &f).await?;
        if cancel {
            timeout(Duration::from_secs(115), async {
                for which in 0..3 {
                    held_cancel(&work, &peer, &observer, &f, which).await?;
                }
                mark("SADPG017");
                println!("SAD_CANCEL_COMPLETE");
                Ok::<(), &'static str>(())
            })
            .await
            .map_err(|_| "SAD_METHOD_DEADLINE")?
        } else {
            timeout(
                Duration::from_secs(115),
                basic_cases(&work, &peer, &observer, &f, &epoch),
            )
            .await
            .map_err(|_| "SAD_METHOD_DEADLINE")?
        }
    }
    .await;
    let restored: Checked<()> = if let Some((before, unowned)) = &originals {
        timeout(
            Duration::from_secs(15),
            cleanup(&observer, &f, before, unowned),
        )
        .await
        .map_err(|_| "SAD_CLEAN_DEADLINE")
        .and_then(|value| value)
    } else {
        Ok(())
    };
    let a = timeout(Duration::from_secs(5), work.close())
        .await
        .map_err(|_| "SAD_WORK_CLOSE");
    let b = timeout(Duration::from_secs(5), peer.close())
        .await
        .map_err(|_| "SAD_PEER_CLOSE");
    let c = timeout(Duration::from_secs(5), observer.close())
        .await
        .map_err(|_| "SAD_OBSERVER_CLOSE");
    result?;
    restored?;
    a?;
    b?;
    c?;
    if !cancel && epoch == "initial" {
        mark("SADPG018");
    }
    Ok(())
}
#[tokio::test]
#[ignore = "requires explicit parent-owned formal PG18 role/database/epoch fixture"]
async fn settings_domain_parent_basic_postgres() {
    if let Err(category) = run(false).await {
        panic!("SAD_COMPONENT_FAILURE {category}");
    }
}
#[tokio::test]
#[ignore = "requires explicit parent-owned formal PG18 held-blocker cancellation fixture"]
async fn settings_domain_parent_cancel_postgres() {
    if let Err(category) = run(true).await {
        panic!("SAD_COMPONENT_FAILURE {category}");
    }
}
