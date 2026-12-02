//! Real formal-PG UOW checks. The driver supplies an owned nonce DB/runtime login.
//! Uses the production Catalog adapter, never a fake outbox or a receiver ACK.
use flare_admin_iam::api::RoleChangeOutbox as Outbox;
use flare_admin_iam::api::permission_catalog;
use flare_admin_iam::api::{IamKeys, RoleBundleTransaction, role_bundle};
use sqlx::{Connection, PgConnection, PgPool};
use std::collections::BTreeSet;
use std::time::Duration;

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
        'outbox',(SELECT json_agg(o ORDER BY id) FROM platform_catalog.flare_control_outbox o),
        'watermarks',(SELECT json_agg(w ORDER BY app_id,kind) FROM platform_catalog.flare_control_snapshot_versions w))::text")
        .fetch_one(pool).await, "BRB snapshot unavailable")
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
    let universe = checked(
        permission_catalog::facts_for_codes(codes.clone()),
        "BRB classification unavailable",
    )?;
    let selected = checked(permission_catalog::builtin_roles(), "BRB rules unavailable")?;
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
        role_bundle::publish(&pool, &keys, &Outbox, false).await,
        "BRB initial publication failed",
    )?;
    require(
        initial["status"] == "published",
        "BRB initial publication absent",
    )?;
    let linked: bool = checked(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.flare_role_bundle_state s
        JOIN platform_catalog.flare_control_outbox o ON o.version=s.version AND o.kind='role_bundle'
        JOIN platform_catalog.flare_control_snapshot_versions w ON w.app_id=o.app_id AND w.kind=o.kind AND w.version=o.version
        WHERE o.app_id='*' AND o.target='im' AND o.payload->>'version'=s.version::text)").fetch_one(&pool).await, "BRB intent unavailable")?;
    require(linked, "BRB state/outbox/watermark not linked")?;
    pass("BRB002");

    let mut tx = checked(pool.begin().await, "BRB transaction unavailable")?;
    let mut fenced = checked(
        RoleBundleTransaction::lock(&mut tx).await,
        "BRB lock failed",
    )?;
    checked(sqlx::query("UPDATE platform_iam.flare_iam_permissions SET name='BRB caller metadata' WHERE code='im:users'")
        .execute(&mut **fenced.transaction()).await, "BRB caller write failed")?;
    let prepared = checked(
        fenced.prepare(&keys, &Outbox, false).await,
        "BRB unchanged preparation failed",
    )?;
    require(
        !prepared.changed(),
        "BRB metadata incorrectly changes authorization",
    )?;
    checked(tx.commit().await, "BRB unchanged caller commit failed")?;
    let name: String = checked(
        sqlx::query_scalar(
            "SELECT name FROM platform_iam.flare_iam_permissions WHERE code='im:users'",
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
    checked(sqlx::query("WITH permission AS (INSERT INTO platform_iam.flare_iam_permissions(code,name,resource_type,visible) VALUES('im:brb:rollback','fixture','api',false) RETURNING id) INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT r.id,p.id FROM platform_iam.flare_iam_roles r CROSS JOIN permission p WHERE r.builtin_key='platform_admin'")
        .execute(&mut **fenced.transaction()).await, "BRB rollback write failed")?;
    let prepared = checked(
        fenced.prepare(&keys, &Outbox, false).await,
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
        "BRB data/state/outbox/watermark rollback incomplete",
    )?;
    // The actual version sequence is nontransactional; gaps are allowed, never a rollback claim.
    pass("BRB004");

    let mut tx = checked(pool.begin().await, "BRB commit transaction unavailable")?;
    let mut fenced = checked(
        RoleBundleTransaction::lock(&mut tx).await,
        "BRB commit lock failed",
    )?;
    checked(sqlx::query("WITH permission AS (INSERT INTO platform_iam.flare_iam_permissions(code,name,resource_type,visible) VALUES('im:brb:commit','fixture','api',false) RETURNING id) INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT r.id,p.id FROM platform_iam.flare_iam_roles r CROSS JOIN permission p WHERE r.builtin_key='platform_admin'")
        .execute(&mut **fenced.transaction()).await, "BRB commit write failed")?;
    let prepared = checked(
        fenced.prepare(&keys, &Outbox, false).await,
        "BRB commit prepare failed",
    )?;
    require(prepared.changed(), "BRB changed intent absent")?;
    checked(tx.commit().await, "BRB caller commit failed")?;
    let linked: bool = checked(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.flare_role_bundle_state s
        JOIN platform_catalog.flare_control_outbox o ON o.version=s.version AND o.kind='role_bundle'
        JOIN platform_catalog.flare_control_snapshot_versions w ON w.app_id='*' AND w.kind=o.kind AND w.version=s.version
        WHERE s.version=$1 AND EXISTS(SELECT 1 FROM jsonb_array_elements(o.payload->'roles') r
          WHERE r->'permissions' ? 'im:brb:commit'))").bind(prepared.version()).fetch_one(&pool).await, "BRB committed intent unavailable")?;
    require(linked, "BRB changed permission not atomically in intent")?;
    pass("BRB005");

    checked(sqlx::raw_sql("CREATE FUNCTION platform_catalog.brb_fail() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RAISE EXCEPTION 'fixture'; END$$;
        CREATE TRIGGER brb_fail BEFORE INSERT ON platform_catalog.flare_control_outbox FOR EACH ROW EXECUTE FUNCTION platform_catalog.brb_fail()")
        .execute(&admin).await, "BRB failure injector unavailable")?;
    let before = snapshot(&pool).await?;
    let mut tx = checked(pool.begin().await, "BRB failure transaction unavailable")?;
    let mut fenced = checked(
        RoleBundleTransaction::lock(&mut tx).await,
        "BRB failure lock failed",
    )?;
    checked(sqlx::query("WITH permission AS (INSERT INTO platform_iam.flare_iam_permissions(code,name,resource_type,visible) VALUES('im:brb:fail','fixture','api',false) RETURNING id) INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT r.id,p.id FROM platform_iam.flare_iam_roles r CROSS JOIN permission p WHERE r.builtin_key='platform_admin'")
        .execute(&mut **fenced.transaction()).await, "BRB failure caller write failed")?;
    require(
        fenced.prepare(&keys, &Outbox, false).await.is_err(),
        "BRB outbox failure hidden",
    )?;
    checked(tx.rollback().await, "BRB failure rollback failed")?;
    require(
        snapshot(&pool).await? == before,
        "BRB failure left caller/state/outbox effects",
    )?;
    checked(sqlx::raw_sql("DROP TRIGGER brb_fail ON platform_catalog.flare_control_outbox; DROP FUNCTION platform_catalog.brb_fail()")
        .execute(&admin).await, "BRB injector cleanup failed")?;
    pass("BRB006");

    let before = snapshot(&pool).await?;
    let mut blocker = checked(admin.begin().await, "BRB blocker unavailable")?;
    checked(
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(0x464c4152455631_i64)
            .execute(&mut *blocker)
            .await,
        "BRB clock lock unavailable",
    )?;
    let cancel_url = runtime_url.clone();
    let cancel_keys = keys.clone();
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
        sqlx::query("WITH permission AS (INSERT INTO platform_iam.flare_iam_permissions(code,name,resource_type,visible) VALUES('im:brb:cancel','fixture','api',false) RETURNING id) INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT r.id,p.id FROM platform_iam.flare_iam_roles r CROSS JOIN permission p WHERE r.builtin_key='platform_admin'")
            .execute(&mut **fenced.transaction()).await?;
        fenced
            .prepare(&cancel_keys, &Outbox, false)
            .await
            .map_err(|_| sqlx::Error::Protocol("BRB prepare".into()))?;
        tx.commit().await
    });
    let waiting = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let pid: Option<i32> = sqlx::query_scalar(
                "SELECT pid FROM pg_stat_activity WHERE datname=current_database()
                AND application_name='brb-cancel' AND wait_event='advisory'",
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
        role_bundle::publish(&pool, &keys, &Outbox, false).await,
        "BRB recovery publication failed",
    )?;
    require(
        report["status"] == "unchanged" && snapshot(&pool).await? == before,
        "BRB recovery did not preserve committed state",
    )?;
    pass("BRB008");
    let sequence_before: i64 = checked(
        sqlx::query_scalar("SELECT last_value FROM platform_catalog.flare_control_version_seq")
            .fetch_one(&pool)
            .await,
        "BRB cap clock unavailable",
    )?;
    let mut tx = checked(pool.begin().await, "BRB cap transaction unavailable")?;
    let mut fenced = checked(
        RoleBundleTransaction::lock(&mut tx).await,
        "BRB cap lock failed",
    )?;
    // Formal 0047 deliberately retains the old cross-schema FK until R4-5f.
    // Satisfy it in this SAME disposable UOW; never remove a production guard.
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
        matches!(fenced.prepare(&keys, &Outbox, false).await,
            Err(flare_admin_kernel::api::Error::Validation(message)) if message=="RoleBundle exceeds receiver limits"),
        "BRB overflow silently truncated or published",
    )?;
    checked(tx.rollback().await, "BRB cap rollback failed")?;
    let sequence_after: i64 = checked(
        sqlx::query_scalar("SELECT last_value FROM platform_catalog.flare_control_version_seq")
            .fetch_one(&pool)
            .await,
        "BRB cap clock recovery unavailable",
    )?;
    require(
        sequence_before == sequence_after && snapshot(&pool).await? == before,
        "BRB overflow allocated a version or left role/outbox effects",
    )?;
    pass("BRB009");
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
