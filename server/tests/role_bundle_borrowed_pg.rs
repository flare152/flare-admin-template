//! Real formal-PG UOW checks. The driver supplies an owned nonce DB/runtime login.
//! Uses IAM's own outbox, never a receiver ACK; BRB010 and BRB014 swap in host outboxes and
//! BRB011-016 host role grants (one host call per tenant).
use flare_admin_iam::api::{
    BindingScope, IamHost, IamKeys, Postgres, ProjectionOutbox, RoleBundleTransaction, RoleGrants,
    StaffAuthority, handlers::QueryHandler, role_bundle,
};
use flare_admin_kernel::api::InTx;
use serde_json::Value;
use sqlx::{Connection, PgConnection, PgPool};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A host outbox that keeps the events it receives in memory.
#[derive(Default)]
struct Recorded(Mutex<Vec<(i64, Value)>>);
#[async_trait::async_trait]
impl ProjectionOutbox for Recorded {
    async fn next_version(&self, _: &mut InTx<'_>) -> flare_admin_kernel::api::Result<i64> {
        Ok(9_000_000 + self.0.lock().unwrap().len() as i64)
    }
    async fn insert_role_bundle(
        &self,
        _: &mut InTx<'_>,
        version: i64,
        payload: &Value,
    ) -> flare_admin_kernel::api::Result<()> {
        self.0.lock().unwrap().push((version, payload.clone()));
        Ok(())
    }
}

/// One `codes` call: the tenant and the roles asked about.
type Call = (String, Vec<String>);

/// Host grants a test sets: every tenant role it is asked about holds these codes. Records
/// each call's tenant and roles.
#[derive(Clone, Default)]
struct HostGrants {
    codes: Arc<Mutex<BTreeSet<String>>>,
    calls: Arc<Mutex<Vec<Call>>>,
}
impl HostGrants {
    fn set(&self, codes: &[&str]) {
        *self.codes.lock().unwrap() = codes.iter().map(|code| code.to_string()).collect();
    }
    fn take_calls(&self) -> Vec<Call> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}
#[async_trait::async_trait]
impl RoleGrants for HostGrants {
    async fn codes(
        &self,
        _: &mut InTx<'_>,
        tenant: &str,
        roles: &[String],
    ) -> flare_admin_kernel::api::Result<BTreeMap<String, BTreeSet<String>>> {
        self.calls
            .lock()
            .unwrap()
            .push((tenant.to_owned(), roles.to_vec()));
        let codes = self.codes.lock().unwrap().clone();
        Ok(roles
            .iter()
            .map(|role| (role.clone(), codes.clone()))
            .collect())
    }
    async fn check_assignable(
        &self,
        _: &mut InTx<'_>,
        _: &str,
        _: &StaffAuthority,
    ) -> flare_admin_kernel::api::Result<()> {
        Ok(())
    }
}

/// A host outbox that always returns the same version and records what it receives.
struct Fixed(i64, Mutex<Vec<i64>>);
#[async_trait::async_trait]
impl ProjectionOutbox for Fixed {
    async fn next_version(&self, _: &mut InTx<'_>) -> flare_admin_kernel::api::Result<i64> {
        Ok(self.0)
    }
    async fn insert_role_bundle(
        &self,
        _: &mut InTx<'_>,
        version: i64,
        _: &Value,
    ) -> flare_admin_kernel::api::Result<()> {
        self.1.lock().unwrap().push(version);
        Ok(())
    }
}

/// A host granting each role it is asked about `n` codes of its own.
struct PerRole(usize);
#[async_trait::async_trait]
impl RoleGrants for PerRole {
    async fn codes(
        &self,
        _: &mut InTx<'_>,
        _: &str,
        roles: &[String],
    ) -> flare_admin_kernel::api::Result<BTreeMap<String, BTreeSet<String>>> {
        Ok(roles
            .iter()
            .map(|role| {
                let codes = (0..self.0)
                    .map(|n| format!("ext:{role}:op{n:04}"))
                    .collect();
                (role.clone(), codes)
            })
            .collect())
    }
    async fn check_assignable(
        &self,
        _: &mut InTx<'_>,
        _: &str,
        _: &StaffAuthority,
    ) -> flare_admin_kernel::api::Result<()> {
        Ok(())
    }
}

/// A host that also answers for the platform role it was never asked about.
struct Stray;
#[async_trait::async_trait]
impl RoleGrants for Stray {
    async fn codes(
        &self,
        _: &mut InTx<'_>,
        _: &str,
        _: &[String],
    ) -> flare_admin_kernel::api::Result<BTreeMap<String, BTreeSet<String>>> {
        Ok(BTreeMap::from([(
            "18000003".to_string(),
            BTreeSet::from(["ext:brb:stray".to_string()]),
        )]))
    }
    async fn check_assignable(
        &self,
        _: &mut InTx<'_>,
        _: &str,
        _: &StaffAuthority,
    ) -> flare_admin_kernel::api::Result<()> {
        Ok(())
    }
}

/// The permissions the role-change event at `version` carries for `role`.
async fn event_codes(pool: &PgPool, version: i64, role: &str) -> Checked<Vec<String>> {
    let codes: Option<Value> = checked(
        sqlx::query_scalar(
            "SELECT r->'permissions' FROM platform_iam.role_change_events o,
            jsonb_array_elements(o.payload->'roles') r WHERE o.version=$1 AND r->>'role_id'=$2",
        )
        .bind(version)
        .bind(role)
        .fetch_optional(pool)
        .await,
        "BRB event unavailable",
    )?;
    checked(
        serde_json::from_value(codes.ok_or("BRB role absent from event")?),
        "BRB event permissions",
    )
}

type Checked<T> = Result<T, &'static str>;
fn checked<T, E>(value: Result<T, E>, id: &'static str) -> Checked<T> {
    value.map_err(|_| id)
}
fn require(value: bool, id: &'static str) -> Checked<()> {
    if value { Ok(()) } else { Err(id) }
}
fn pass(id: &'static str) {
    println!("{id} PASS");
}

async fn snapshot(pool: &PgPool) -> Checked<String> {
    checked(sqlx::query_scalar("SELECT json_build_object(
        'permissions',(SELECT json_agg(p ORDER BY id) FROM platform_iam.flare_iam_permissions p),
        'roles',(SELECT json_agg(r ORDER BY id) FROM platform_iam.flare_iam_roles r),
        'tenants',(SELECT json_agg(t ORDER BY id) FROM platform_catalog.tenants t),
        'state',(SELECT json_agg(s) FROM platform_iam.flare_role_bundle_state s),
        'outbox',(SELECT json_agg(o ORDER BY version) FROM platform_iam.role_change_events o))::text")
        .fetch_one(pool).await, "BRB snapshot unavailable")
}

async fn authorization_snapshot_roundtrip(pool: &PgPool, host: &IamHost) -> Checked<()> {
    let reads = QueryHandler {
        read: Postgres {
            pool: pool.clone(),
            host: host.clone(),
        },
    };
    checked(sqlx::query(
        "INSERT INTO platform_iam.flare_auth_personal_tokens(id,user_id,name,token_hash,expires_at)
         VALUES('18000004','18000002','snapshot-fixture',repeat('a',64),public.ms_now()+600000)"
    ).execute(pool).await, "authorization token fixture failed")?;
    let platform = BindingScope::Platform;
    let first = checked(
        reads.authorization_snapshot(&platform).await,
        "authorization snapshot unavailable",
    )?;
    require(
        first
            .grants
            .iter()
            .any(|row| row.subject_id == "18000002" && row.roles == ["18000003"]),
        "authorization snapshot lost an active binding",
    )?;
    require(
        first
            .token_digests
            .iter()
            .any(|row| row.subject_id == "18000002" && row.digest == "a".repeat(64)),
        "personal token digest unavailable",
    )?;
    let scoped = checked(BindingScope::tenant("98765"), "invalid fixture tenant")?;
    let other = checked(
        reads.authorization_snapshot(&scoped).await,
        "tenant snapshot unavailable",
    )?;
    require(
        other.grants.is_empty() && other.token_digests.is_empty(),
        "tenant snapshot contained platform credentials",
    )?;
    checked(sqlx::query(
        "UPDATE platform_iam.flare_auth_personal_tokens SET revoked_at=public.ms_now() WHERE id='18000004'"
    ).execute(pool).await, "fixture revocation failed")?;
    let next = checked(
        reads.authorization_snapshot(&platform).await,
        "authorization snapshot unavailable after revocation",
    )?;
    require(
        first.version.permission_epoch == next.version.permission_epoch
            && first.version != next.version,
        "personal token revocation did not change the scoped validator",
    )?;
    require(
        !next
            .token_digests
            .iter()
            .any(|row| row.token_id == "18000004"),
        "revoked credential remained in projection",
    )?;
    Ok(())
}

async fn session_revocations_roundtrip(pool: &PgPool, host: &IamHost) -> Checked<()> {
    let reads = QueryHandler {
        read: Postgres {
            pool: pool.clone(),
            host: host.clone(),
        },
    };
    let before = checked(
        reads.session_revocations().await,
        "initial session revocations unavailable",
    )?;
    checked(
        sqlx::query(
            "INSERT INTO platform_iam.flare_auth_session_revocations(jti,expires_at)
             VALUES ('snapshot-revoked',public.ms_now()+600000),
                    ('snapshot-expired',public.ms_now()-600000)",
        )
        .execute(pool)
        .await,
        "session revocation fixtures failed",
    )?;
    let revocations = checked(
        reads.session_revocations().await,
        "session revocations unavailable",
    )?;
    require(
        revocations.permission_epoch == before.permission_epoch
            && revocations.jtis.iter().any(|jti| jti == "snapshot-revoked")
            && !revocations.jtis.iter().any(|jti| jti == "snapshot-expired"),
        "session revocations lost the active denial or retained an expired denial",
    )?;
    Ok(())
}

async fn run() -> Checked<()> {
    let admin_url = checked(
        std::env::var("PERMISSION_CATALOG_ADMIN_URL"),
        "BRB admin missing",
    )?;
    let runtime_url = checked(
        std::env::var("PERMISSION_CATALOG_RUNTIME_URL"),
        "BRB runtime missing",
    )?;
    let owner = checked(
        std::env::var("PERMISSION_CATALOG_OWNER"),
        "BRB owner missing",
    )?;
    let admin = checked(
        PgPool::connect(&admin_url).await,
        "BRB admin connection failed",
    )?;
    let pool = checked(
        PgPool::connect(&runtime_url).await,
        "BRB runtime connection failed",
    )?;
    let (database, comment): (String, String) = checked(sqlx::query_as(
        "SELECT current_database(),shobj_description(oid,'pg_database') FROM pg_database WHERE datname=current_database()")
        .fetch_one(&admin).await, "BRB ownership unavailable")?;
    require(
        database
            .strip_prefix("flare_catalog_test_")
            .is_some_and(|v| v.len() == 16 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            && comment == owner
            && owner == format!("codex-r4-permission-catalog:{database}"),
        "BRB refuses non-owned database",
    )?;
    let same: String = checked(
        sqlx::query_scalar("SELECT current_database()")
            .fetch_one(&pool)
            .await,
        "BRB runtime identity unavailable",
    )?;
    require(same == database, "BRB runtime database differs")?;
    let codes: Vec<String> = checked(
        sqlx::query_scalar("SELECT code FROM platform_iam.flare_iam_permissions ORDER BY code")
            .fetch_all(&pool)
            .await,
        "BRB directory unavailable",
    )?;
    let host = checked(
        flare_admin::bootstrap::wire::iam::host(),
        "BRB catalog unavailable",
    )?;
    let universe = host.catalog.facts_for_codes(codes.clone());
    let selected = host.catalog.builtin_roles();
    let grants = checked(
        selected.select("platform_admin", &universe, &BTreeSet::new()),
        "BRB rules invalid",
    )?;
    require(
        grants.contains("admin:rbac:roles") && grants.contains("catalog:tenants:read"),
        "BRB declared platform administrator grants missing",
    )?;
    pass("BRB001");

    checked(sqlx::raw_sql("INSERT INTO platform_iam.flare_iam_employees(id,tenant_id,username,password_hash) VALUES('18000002',NULL,'brb-staff-fixture','not-a-login');
        INSERT INTO platform_iam.flare_iam_roles(id,scope_type,tenant_id,code,name,builtin_key) VALUES('18000003','platform',NULL,'brb-platform','Fixture','platform_admin'); INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) VALUES('18000002','18000003','platform','')")
        .execute(&pool).await,"BRB active staff fixture failed")?;
    let keys = IamKeys::ed25519("brb-test", &[7; 32]);
    let initial = checked(
        role_bundle::publish(&pool, &host, &keys, false).await,
        "BRB initial publication failed",
    )?;
    require(
        initial["status"] == "published",
        "BRB initial publication absent",
    )?;
    let linked: bool = checked(
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM platform_iam.flare_role_bundle_state s
        JOIN platform_iam.role_change_events o ON o.version=s.version
        WHERE o.payload->>'version'=s.version::text)",
        )
        .fetch_one(&pool)
        .await,
        "BRB intent unavailable",
    )?;
    require(linked, "BRB state/outbox not linked")?;
    pass("BRB002");
    authorization_snapshot_roundtrip(&pool, &host).await?;

    let mut tx = checked(pool.begin().await, "BRB transaction unavailable")?;
    let mut fenced = checked(
        RoleBundleTransaction::lock(&mut tx).await,
        "BRB lock failed",
    )?;
    checked(sqlx::query("UPDATE platform_iam.flare_iam_permissions SET name='BRB caller metadata' WHERE code='admin:dictionaries'")
        .execute(&mut **fenced.transaction()).await, "BRB caller write failed")?;
    let prepared = checked(
        fenced.prepare(&host, &keys, false).await,
        "BRB unchanged preparation failed",
    )?;
    require(
        !prepared.changed(),
        "BRB metadata incorrectly changes authorization",
    )?;
    checked(tx.commit().await, "BRB unchanged caller commit failed")?;
    let name: String = checked(
        sqlx::query_scalar(
            "SELECT name FROM platform_iam.flare_iam_permissions WHERE code='admin:dictionaries'",
        )
        .fetch_one(&pool)
        .await,
        "BRB caller read unavailable",
    )?;
    require(
        name == "BRB caller metadata",
        "BRB unchanged preparation rolled back caller",
    )?;
    pass("BRB003");

    let before = snapshot(&pool).await?;
    let mut tx = checked(pool.begin().await, "BRB rollback transaction unavailable")?;
    let mut fenced = checked(
        RoleBundleTransaction::lock(&mut tx).await,
        "BRB rollback lock failed",
    )?;
    checked(sqlx::query("WITH permission AS (INSERT INTO platform_iam.flare_iam_permissions(code,name,resource_type,visible) VALUES('admin:brb:rollback','fixture','api',false) RETURNING id) INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT r.id,p.id FROM platform_iam.flare_iam_roles r CROSS JOIN permission p WHERE r.builtin_key='platform_admin'")
        .execute(&mut **fenced.transaction()).await, "BRB rollback write failed")?;
    let prepared = checked(
        fenced.prepare(&host, &keys, false).await,
        "BRB rollback prepare failed",
    )?;
    require(
        prepared.changed(),
        "BRB changed active grant did not prepare publication",
    )?;
    require(
        snapshot(&pool).await? == before,
        "BRB uncommitted state leaked",
    )?;
    checked(tx.rollback().await, "BRB rollback failed")?;
    require(
        snapshot(&pool).await? == before,
        "BRB data/state/outbox rollback incomplete",
    )?;
    // The actual version sequence is nontransactional; gaps are allowed, never a rollback claim.
    pass("BRB004");

    let mut tx = checked(pool.begin().await, "BRB commit transaction unavailable")?;
    let mut fenced = checked(
        RoleBundleTransaction::lock(&mut tx).await,
        "BRB commit lock failed",
    )?;
    checked(sqlx::query("WITH permission AS (INSERT INTO platform_iam.flare_iam_permissions(code,name,resource_type,visible) VALUES('admin:brb:commit','fixture','api',false) RETURNING id) INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT r.id,p.id FROM platform_iam.flare_iam_roles r CROSS JOIN permission p WHERE r.builtin_key='platform_admin'")
        .execute(&mut **fenced.transaction()).await, "BRB commit write failed")?;
    let prepared = checked(
        fenced.prepare(&host, &keys, false).await,
        "BRB commit prepare failed",
    )?;
    require(prepared.changed(), "BRB changed intent absent")?;
    checked(tx.commit().await, "BRB caller commit failed")?;
    let linked: bool = checked(
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM platform_iam.flare_role_bundle_state s
        JOIN platform_iam.role_change_events o ON o.version=s.version
        WHERE s.version=$1 AND EXISTS(SELECT 1 FROM jsonb_array_elements(o.payload->'roles') r
          WHERE r->'permissions' ? 'admin:brb:commit'))",
        )
        .bind(prepared.version())
        .fetch_one(&pool)
        .await,
        "BRB committed intent unavailable",
    )?;
    require(linked, "BRB changed permission not atomically in intent")?;
    pass("BRB005");

    checked(sqlx::raw_sql("CREATE FUNCTION platform_iam.brb_fail() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RAISE EXCEPTION 'fixture'; END$$;
        CREATE TRIGGER brb_fail BEFORE INSERT ON platform_iam.role_change_events FOR EACH ROW EXECUTE FUNCTION platform_iam.brb_fail()")
        .execute(&admin).await, "BRB failure injector unavailable")?;
    let before = snapshot(&pool).await?;
    let mut tx = checked(pool.begin().await, "BRB failure transaction unavailable")?;
    let mut fenced = checked(
        RoleBundleTransaction::lock(&mut tx).await,
        "BRB failure lock failed",
    )?;
    checked(sqlx::query("WITH permission AS (INSERT INTO platform_iam.flare_iam_permissions(code,name,resource_type,visible) VALUES('admin:brb:fail','fixture','api',false) RETURNING id) INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT r.id,p.id FROM platform_iam.flare_iam_roles r CROSS JOIN permission p WHERE r.builtin_key='platform_admin'")
        .execute(&mut **fenced.transaction()).await, "BRB failure caller write failed")?;
    require(
        fenced.prepare(&host, &keys, false).await.is_err(),
        "BRB outbox failure hidden",
    )?;
    checked(tx.rollback().await, "BRB failure rollback failed")?;
    require(
        snapshot(&pool).await? == before,
        "BRB failure left caller/state/outbox effects",
    )?;
    checked(sqlx::raw_sql("DROP TRIGGER brb_fail ON platform_iam.role_change_events; DROP FUNCTION platform_iam.brb_fail()")
        .execute(&admin).await, "BRB injector cleanup failed")?;
    pass("BRB006");

    let before = snapshot(&pool).await?;
    let mut blocker = checked(admin.begin().await, "BRB blocker unavailable")?;
    // Holding the outbox makes the publication wait after the caller's write.
    checked(
        sqlx::query("LOCK TABLE platform_iam.role_change_events IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *blocker)
            .await,
        "BRB outbox lock unavailable",
    )?;
    let cancel_url = runtime_url.clone();
    let cancel_keys = keys.clone();
    let cancel_host = host.clone();
    let task = tokio::spawn(async move {
        // Owned physical connection: abort retires it, not an unread response into a pool.
        let mut connection = PgConnection::connect(&cancel_url).await?;
        sqlx::query("SET application_name='brb-cancel'")
            .execute(&mut connection)
            .await?;
        let mut tx = connection.begin().await?;
        let mut fenced = RoleBundleTransaction::lock(&mut tx)
            .await
            .map_err(|_| sqlx::Error::Protocol("BRB lock".into()))?;
        sqlx::query("WITH permission AS (INSERT INTO platform_iam.flare_iam_permissions(code,name,resource_type,visible) VALUES('admin:brb:cancel','fixture','api',false) RETURNING id) INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT r.id,p.id FROM platform_iam.flare_iam_roles r CROSS JOIN permission p WHERE r.builtin_key='platform_admin'")
            .execute(&mut **fenced.transaction()).await?;
        fenced
            .prepare(&cancel_host, &cancel_keys, false)
            .await
            .map_err(|_| sqlx::Error::Protocol("BRB prepare".into()))?;
        tx.commit().await
    });
    let waiting = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let pid: Option<i32> = sqlx::query_scalar(
                "SELECT pid FROM pg_stat_activity WHERE datname=current_database()
                AND application_name='brb-cancel' AND wait_event='relation'",
            )
            .fetch_optional(&admin)
            .await?;
            if let Some(pid) = pid {
                return Ok::<_, sqlx::Error>(pid);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    // Always abort our task before propagating probe failure; never detach a lock waiter.
    task.abort();
    require(
        task.await.is_err_and(|e| e.is_cancelled()),
        "BRB cancel join failed",
    )?;
    let pid = checked(
        checked(waiting, "BRB wait observation timed out")?,
        "BRB wait observation failed",
    )?;
    checked(blocker.rollback().await, "BRB blocker release failed")?;
    checked(
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let present: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE pid=$1)",
                )
                .bind(pid)
                .fetch_one(&admin)
                .await?;
                if !present {
                    return Ok::<_, sqlx::Error>(());
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await,
        "BRB cancelled backend still present",
    )?
    .map_err(|_| "BRB retirement query failed")?;
    require(
        snapshot(&pool).await? == before,
        "BRB cancellation left partial state",
    )?;
    pass("BRB007");

    let report = checked(
        role_bundle::publish(&pool, &host, &keys, false).await,
        "BRB recovery publication failed",
    )?;
    require(
        report["status"] == "unchanged" && snapshot(&pool).await? == before,
        "BRB recovery did not preserve committed state",
    )?;
    pass("BRB008");
    let sequence_before: i64 = checked(
        sqlx::query_scalar("SELECT last_value FROM platform_iam.role_change_version")
            .fetch_one(&admin)
            .await,
        "BRB cap clock unavailable",
    )?;
    let mut tx = checked(pool.begin().await, "BRB cap transaction unavailable")?;
    let mut fenced = checked(
        RoleBundleTransaction::lock(&mut tx).await,
        "BRB cap lock failed",
    )?;
    // The roles belong to a real tenant created in this SAME disposable UOW.
    checked(
        sqlx::query(
            "INSERT INTO platform_catalog.tenants(id,code,name)
        VALUES('18000001','brb-cap-fixture','fixture')",
        )
        .execute(&mut **fenced.transaction())
        .await,
        "BRB cap tenant unavailable",
    )?;
    checked(
        sqlx::query(
            "INSERT INTO platform_iam.flare_iam_roles(tenant_id,code,name)
        SELECT '18000001','brb-cap-'||n,'fixture' FROM generate_series(1,4097) n",
        )
        .execute(&mut **fenced.transaction())
        .await,
        "BRB cap roles unavailable",
    )?;
    checked(sqlx::query("INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) SELECT '18000002',id,'tenant','18000001' FROM platform_iam.flare_iam_roles WHERE tenant_id='18000001'")
        .execute(&mut **fenced.transaction()).await,"BRB cap active bindings failed")?;
    require(
        matches!(fenced.prepare(&host, &keys, false).await,
            Err(flare_admin_kernel::api::Error::Validation(message)) if message=="RoleBundle exceeds receiver limits"),
        "BRB overflow silently truncated or published",
    )?;
    checked(tx.rollback().await, "BRB cap rollback failed")?;
    let sequence_after: i64 = checked(
        sqlx::query_scalar("SELECT last_value FROM platform_iam.role_change_version")
            .fetch_one(&admin)
            .await,
        "BRB cap clock recovery unavailable",
    )?;
    require(
        sequence_before == sequence_after && snapshot(&pool).await? == before,
        "BRB overflow allocated a version or left role/outbox effects",
    )?;
    pass("BRB009");

    // A host outbox replaces IAM's: the role change is routed to it and IAM's table stays
    // untouched. (The fake keeps events in memory; it proves routing, not transactional coupling.)
    let recorded = Arc::new(Recorded::default());
    let hosted = IamHost {
        outbox: recorded.clone(),
        ..host.clone()
    };
    let events: i64 = checked(
        sqlx::query_scalar("SELECT count(*) FROM platform_iam.role_change_events")
            .fetch_one(&pool)
            .await,
        "BRB events unavailable",
    )?;
    let mut tx = checked(
        pool.begin().await,
        "BRB host outbox transaction unavailable",
    )?;
    let mut fenced = checked(
        RoleBundleTransaction::lock(&mut tx).await,
        "BRB host outbox lock failed",
    )?;
    checked(sqlx::query("WITH permission AS (INSERT INTO platform_iam.flare_iam_permissions(code,name,resource_type,visible) VALUES('admin:brb:hosted','fixture','api',false) RETURNING id) INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT r.id,p.id FROM platform_iam.flare_iam_roles r CROSS JOIN permission p WHERE r.builtin_key='platform_admin'")
        .execute(&mut **fenced.transaction()).await, "BRB host outbox write failed")?;
    let prepared = checked(
        fenced.prepare(&hosted, &keys, false).await,
        "BRB host outbox prepare failed",
    )?;
    let in_tx: i64 = checked(
        sqlx::query_scalar("SELECT count(*) FROM platform_iam.role_change_events")
            .fetch_one(&mut *tx)
            .await,
        "BRB events in transaction unavailable",
    )?;
    checked(tx.rollback().await, "BRB host outbox rollback failed")?;
    let received = recorded.0.lock().unwrap().clone();
    require(
        prepared.changed()
            && in_tx == events
            && received.len() == 1
            && received[0].0 == prepared.version()
            && received[0].1["version"] == prepared.version()
            && received[0].1["roles"].as_array().is_some_and(|roles| {
                roles.iter().any(|r| {
                    r["permissions"]
                        .as_array()
                        .is_some_and(|p| p.iter().any(|c| c == "admin:brb:hosted"))
                })
            }),
        "BRB010 host outbox did not own the role change",
    )?;
    pass("BRB010");

    // A host outbox whose version does not move past the published one is refused before it
    // receives anything; the caller's transaction then rolls back whole.
    let current: i64 = checked(
        sqlx::query_scalar("SELECT version FROM platform_iam.flare_role_bundle_state")
            .fetch_one(&pool)
            .await,
        "BRB published version unavailable",
    )?;
    for stale in [current, current - 1] {
        let before = snapshot(&pool).await?;
        let backwards = Arc::new(Fixed(stale, Mutex::default()));
        let hosted = IamHost {
            outbox: backwards.clone(),
            ..host.clone()
        };
        let mut tx = checked(
            pool.begin().await,
            "BRB stale version transaction unavailable",
        )?;
        let mut fenced = checked(
            RoleBundleTransaction::lock(&mut tx).await,
            "BRB stale version lock failed",
        )?;
        checked(sqlx::query("WITH permission AS (INSERT INTO platform_iam.flare_iam_permissions(code,name,resource_type,visible) VALUES('admin:brb:stale','fixture','api',false) RETURNING id) INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT r.id,p.id FROM platform_iam.flare_iam_roles r CROSS JOIN permission p WHERE r.builtin_key='platform_admin'")
            .execute(&mut **fenced.transaction()).await, "BRB stale version write failed")?;
        require(
            matches!(
                fenced.prepare(&hosted, &keys, false).await,
                Err(flare_admin_kernel::api::Error::Unavailable)
            ),
            "BRB014 a non-increasing host version was accepted",
        )?;
        checked(tx.rollback().await, "BRB stale version rollback failed")?;
        require(
            backwards.1.lock().unwrap().is_empty() && snapshot(&pool).await? == before,
            "BRB014 a refused host version left an event or effects",
        )?;
    }
    pass("BRB014");

    // Host grants join each tenant role's bundle entry and its hash; platform roles get none.
    checked(sqlx::raw_sql("INSERT INTO platform_catalog.tenants(id,code,name) VALUES('18000010','brb-host-fixture','fixture');
        INSERT INTO platform_iam.flare_iam_roles(id,scope_type,tenant_id,code,name) VALUES('18000011','tenant','18000010','brb-host','Fixture');
        INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) VALUES('18000002','18000011','tenant','18000010');
        INSERT INTO platform_iam.tenant_permissions(tenant_id,permission_id) SELECT '18000010',id FROM platform_iam.flare_iam_permissions WHERE code='admin:dictionaries';
        INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT '18000011',id FROM platform_iam.flare_iam_permissions WHERE code='admin:dictionaries';
        INSERT INTO platform_iam.flare_iam_roles(id,scope_type,tenant_id,code,name) VALUES('18000012','tenant','18000010','brb-host-2','Fixture');
        INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) VALUES('18000002','18000012','tenant','18000010');
        INSERT INTO platform_catalog.tenants(id,code,name) VALUES('18000020','brb-host-other','fixture');
        INSERT INTO platform_iam.flare_iam_roles(id,scope_type,tenant_id,code,name) VALUES('18000021','tenant','18000020','brb-host','Fixture');
        INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) VALUES('18000002','18000021','tenant','18000020')")
        .execute(&pool).await, "BRB host grant fixture failed")?;
    let grants = HostGrants::default();
    let granting = IamHost {
        grants: Arc::new(grants.clone()),
        ..host.clone()
    };
    grants.set(&["ext:brb:send"]);
    let first = checked(
        role_bundle::publish(&pool, &granting, &keys, false).await,
        "BRB host grant publication failed",
    )?;
    let first_version = first["version"].as_i64().ok_or("BRB host grant version")?;
    require(
        first["status"] == "published"
            && event_codes(&pool, first_version, "18000011").await?
                == ["admin:dictionaries", "ext:brb:send"]
            && event_codes(&pool, first_version, "18000012").await? == ["ext:brb:send"]
            && event_codes(&pool, first_version, "18000021").await? == ["ext:brb:send"]
            && !event_codes(&pool, first_version, "18000003")
                .await?
                .iter()
                .any(|code| code.starts_with("ext:")),
        "BRB011 host grants missing from a tenant role or present on a platform role",
    )?;
    // One host call per tenant, carrying all of that tenant's active roles and no platform role.
    let mut calls = grants.take_calls();
    calls.sort();
    require(
        calls
            == [
                (
                    "18000010".to_string(),
                    vec!["18000011".to_string(), "18000012".to_string()],
                ),
                ("18000020".to_string(), vec!["18000021".to_string()]),
            ],
        "BRB011 host grants not read once per tenant",
    )?;
    pass("BRB011");

    let state = |pool: PgPool| async move {
        checked(
            sqlx::query_as::<_, (String, i64)>(
                "SELECT content_hash,version FROM platform_iam.flare_role_bundle_state",
            )
            .fetch_one(&pool)
            .await,
            "BRB state unavailable",
        )
    };
    let published = state(pool.clone()).await?;
    let unchanged = checked(
        role_bundle::publish(&pool, &granting, &keys, false).await,
        "BRB unchanged host grant publication failed",
    )?;
    require(
        unchanged["status"] == "unchanged" && state(pool.clone()).await? == published,
        "BRB012 unchanged host grants republished",
    )?;
    grants.set(&["ext:brb:recall", "ext:brb:send"]);
    let second = checked(
        role_bundle::publish(&pool, &granting, &keys, false).await,
        "BRB changed host grant publication failed",
    )?;
    let republished = state(pool.clone()).await?;
    require(
        second["status"] == "published"
            && republished.1 > published.1
            && republished.0 != published.0
            && event_codes(&pool, republished.1, "18000011").await?
                == ["admin:dictionaries", "ext:brb:recall", "ext:brb:send"],
        "BRB012 a host grant change alone did not publish a new version",
    )?;
    pass("BRB012");

    // A host code that is not an extension code, or a merged role over the per-role bound,
    // refuses the publication before a version is allocated or anything is written.
    let before = snapshot(&pool).await?;
    let sequence_before: i64 = checked(
        sqlx::query_scalar("SELECT last_value FROM platform_iam.role_change_version")
            .fetch_one(&admin)
            .await,
        "BRB host grant clock unavailable",
    )?;
    let overflow: Vec<String> = (0..1024).map(|n| format!("ext:brb:op{n:04}")).collect();
    // A host answering for a role it was not asked about (here the platform role) is refused.
    let stray = IamHost {
        grants: Arc::new(Stray),
        ..host.clone()
    };
    require(
        matches!(
            role_bundle::publish(&pool, &stray, &keys, true).await,
            Err(flare_admin_kernel::api::Error::Unavailable)
        ),
        "BRB013 host grants for an unrequested role published",
    )?;
    for codes in [
        vec!["admin:dictionaries".to_string()],
        vec!["platform:x".to_string()],
    ] {
        grants.set(&codes.iter().map(String::as_str).collect::<Vec<_>>());
        require(
            matches!(
                role_bundle::publish(&pool, &granting, &keys, true).await,
                Err(flare_admin_kernel::api::Error::Unavailable)
            ),
            "BRB013 invalid host grants published",
        )?;
    }
    // 1024 host codes pass on their own; with the role's catalog code the role is over the bound.
    grants.set(&overflow.iter().map(String::as_str).collect::<Vec<_>>());
    require(
        matches!(
            role_bundle::publish(&pool, &granting, &keys, true).await,
            Err(flare_admin_kernel::api::Error::Validation(message))
                if message == "role 18000011 holds more than 1024 permission codes"
        ),
        "BRB013 a merged role over the per-role bound published",
    )?;
    let sequence_after: i64 = checked(
        sqlx::query_scalar("SELECT last_value FROM platform_iam.role_change_version")
            .fetch_one(&admin)
            .await,
        "BRB host grant clock recovery unavailable",
    )?;
    require(
        sequence_before == sequence_after && snapshot(&pool).await? == before,
        "BRB013 refused host grants left a version or effects",
    )?;
    pass("BRB013");

    // A host that leaves a role out and one that answers with no codes compile the same bundle.
    grants.set(&[]);
    let mut tx = checked(pool.begin().await, "BRB omitted transaction unavailable")?;
    let omitted = checked(
        role_bundle::compile(&mut tx, &host, &keys).await,
        "BRB omitted compile failed",
    )?;
    let empty = checked(
        role_bundle::compile(&mut tx, &granting, &keys).await,
        "BRB empty compile failed",
    )?;
    checked(tx.rollback().await, "BRB omitted rollback failed")?;
    require(
        omitted == empty && omitted.content_hash() == empty.content_hash(),
        "BRB015 an empty host answer changed the bundle",
    )?;
    pass("BRB015");

    // The union of valid roles is not bounded: two roles with 600 host codes each still sign in.
    let wide = IamHost {
        grants: Arc::new(PerRole(600)),
        ..host.clone()
    };
    let mut tx = checked(pool.begin().await, "BRB union transaction unavailable")?;
    let authority = checked(
        flare_admin_iam::api::role_bindings::extended_authority(
            &mut tx,
            &wide,
            "18000002",
            &checked(
                flare_admin_iam::api::BindingScope::tenant("18000010"),
                "BRB union scope",
            )?,
        )
        .await,
        "BRB016 two valid roles over the bound together lost their authority",
    )?;
    checked(tx.rollback().await, "BRB union rollback failed")?;
    require(
        authority.role_ids == ["18000011", "18000012"]
            && authority
                .permissions
                .iter()
                .filter(|code| code.starts_with("ext:"))
                .count()
                == 1200,
        "BRB016 union of host codes incomplete",
    )?;
    pass("BRB016");
    session_revocations_roundtrip(&pool, &host).await?;
    pool.close().await;
    admin.close().await;
    Ok(())
}

#[tokio::test]
#[ignore = "driver-owned initialized nonce DB and runtime login required"]
async fn role_bundle_borrowed_real_pg() {
    if let Err(id) = run().await {
        panic!("{id}");
    }
}
