//! Owned initial model: role bindings, staff authority and sessions, NOT a runtime cutover.
use flare_admin_iam::api::Actor;
use flare_admin_iam::api::BindingScope;
use flare_admin_iam::api::RoleChangeOutbox as Outbox;
use flare_admin_iam::api::role_bindings as store;
use flare_admin_iam::api::{IamKeys, RoleBundleTransaction};
use flare_admin_iam::api::{RoleGrants, StaffAuthority};
use flare_admin_iam::api::{StaffResources, StaffSessionIdentity};
use flare_admin_kernel::api::Error;
use flare_admin_kernel::api::{InTx, resources::TenantResources};
use sqlx::PgPool;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

type Check<T> = Result<T, &'static str>;
fn check<T, E>(result: Result<T, E>, id: &'static str) -> Check<T> {
    result.map_err(|_| id)
}
fn require(value: bool, id: &'static str) -> Check<()> {
    if value { Ok(()) } else { Err(id) }
}
fn pass(id: &'static str) {
    println!("{id} PASS");
}
fn actor(id: &str, tenant: Option<&str>) -> Actor {
    Actor {
        id: id.into(),
        name: "fixture".into(),
        tenant_id: tenant.map(str::to_string),
        role: "forged_super_admin".into(),
        must_change_password: false,
    }
}
async fn execute(pool: &PgPool, sql: &str) -> Check<()> {
    check(
        sqlx::raw_sql(sql).execute(pool).await,
        "BIND fixture SQL failed",
    )?;
    Ok(())
}
async fn dump(pool: &PgPool) -> Check<String> {
    check(sqlx::query_scalar("SELECT json_build_object(
   'bindings',(SELECT json_agg(b ORDER BY id) FROM platform_iam.role_bindings b),
   'roles',(SELECT json_agg(r ORDER BY id) FROM platform_iam.flare_iam_roles r),
   'grants',(SELECT json_agg(g ORDER BY role_id,permission_id) FROM platform_iam.flare_iam_role_permissions g),
   'sessions',(SELECT json_agg(s ORDER BY sid) FROM platform_iam.flare_auth_refresh_sessions s),
   'revoked',(SELECT json_agg(j ORDER BY jti) FROM platform_iam.flare_auth_session_revocations j),
   'state',(SELECT json_agg(s) FROM platform_iam.flare_role_bundle_state s),
   'outbox',(SELECT json_agg(o ORDER BY version) FROM platform_iam.role_change_events o))::text")
   .fetch_one(pool).await,"BIND snapshot failed")
}
async fn rejected_sql(pool: &PgPool, sql: &str) -> Check<()> {
    let mut tx = check(pool.begin().await, "BIND reject transaction failed")?;
    let error = sqlx::raw_sql(sql)
        .execute(&mut *tx)
        .await
        .err()
        .ok_or("BIND illegal SQL was accepted")?;
    require(
        error
            .as_database_error()
            .is_some_and(|e| e.code().as_deref() == Some("23514")),
        "BIND wrong rejection category",
    )?;
    check(tx.rollback().await, "BIND reject rollback failed")
}

async fn publisher_waiter(pool: &PgPool) -> Check<()> {
    for _ in 0..100 {
        let waiting: bool = check(
            sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM pg_stat_activity
            WHERE datname=current_database() AND wait_event_type='Lock' AND wait_event='advisory')",
            )
            .fetch_one(pool)
            .await,
            "BIND actual publisher waiter observation failed",
        )?;
        if waiting {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Err("BIND session did not actually wait behind publisher")
}

async fn run() -> Check<()> {
    let admin_url = check(
        std::env::var("PERMISSION_CATALOG_ADMIN_URL"),
        "BIND admin missing",
    )?;
    let runtime_url = check(
        std::env::var("PERMISSION_CATALOG_RUNTIME_URL"),
        "BIND runtime missing",
    )?;
    let owner = check(
        std::env::var("PERMISSION_CATALOG_OWNER"),
        "BIND owner missing",
    )?;
    let admin = check(
        PgPool::connect(&admin_url).await,
        "BIND admin connection failed",
    )?;
    let pool = check(
        PgPool::connect(&runtime_url).await,
        "BIND runtime connection failed",
    )?;
    let (db,comment):(String,String)=check(sqlx::query_as("SELECT current_database(),shobj_description(oid,'pg_database') FROM pg_database WHERE datname=current_database()")
   .fetch_one(&admin).await,"BIND ownership failed")?;
    require(
        db.strip_prefix("flare_catalog_test_")
            .is_some_and(|v| v.len() == 16 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            && comment == owner
            && owner == format!("codex-r4-permission-catalog:{db}"),
        "BIND refuses non-owned DB",
    )?;
    let runtime_db: String = check(
        sqlx::query_scalar("SELECT current_database()")
            .fetch_one(&pool)
            .await,
        "BIND runtime identity failed",
    )?;
    require(runtime_db == db, "BIND wrong runtime DB")?;
    check(
        flare_admin_iam::api::permission_catalog::sync(
            admin
                .acquire()
                .await
                .map_err(|_| "BIND catalog connection")?,
            &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
        )
        .await,
        "BIND permission directory fixture",
    )?;
    execute(&pool,"INSERT INTO platform_catalog.tenants(id,code,name) VALUES('2101','bind-a','fixture'),('2102','bind-b','fixture');
   INSERT INTO platform_iam.flare_iam_employees(id,tenant_id,username,password_hash,display_name) VALUES
   ('2201',NULL,'bind-platform','fixture','fixture'),('2202','2101','bind-owner','fixture','fixture'),
   ('2203','2101','bind-admin','fixture','fixture'),('2204','2101','bind-member','fixture','fixture'),('2205','2102','bind-other','fixture','fixture');
   INSERT INTO platform_iam.flare_iam_roles(id,tenant_id,scope_type,code,name,builtin_key) VALUES
   ('2301','2101','tenant','admin','fixture','tenant_admin'),('2302','2101','tenant','higher','fixture',NULL),
   ('2303','2101','tenant','timeboxed','fixture',NULL);
   INSERT INTO platform_iam.flare_iam_roles(tenant_id,scope_type,code,name,builtin_key)
     SELECT t,'tenant',k,k,k FROM unnest(ARRAY['2101','2102']) t CROSS JOIN unnest(ARRAY['tenant_owner','viewer']) k;
   INSERT INTO platform_iam.flare_iam_roles(scope_type,code,name,builtin_key)
     VALUES('platform','platform_admin','platform_admin','platform_admin') ON CONFLICT DO NOTHING;
   INSERT INTO platform_iam.tenant_permissions(tenant_id,permission_id)
     SELECT '2101',id FROM platform_iam.flare_iam_permissions WHERE code IN ('admin:rbac:employees:assign_roles:manage','admin:dictionaries','admin:dictionaries:delete');
   INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id)
     SELECT '2301',id FROM platform_iam.flare_iam_permissions WHERE code IN ('admin:rbac:employees:assign_roles:manage','admin:dictionaries');
   INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id)
     SELECT '2302',id FROM platform_iam.flare_iam_permissions WHERE code='admin:dictionaries:delete';
   INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id)
     SELECT '2303',id FROM platform_iam.flare_iam_permissions WHERE code='admin:dictionaries';
   INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) VALUES('2203','2301','tenant','2101');
   INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id)
     SELECT '2202',id,'tenant','2101' FROM platform_iam.flare_iam_roles WHERE tenant_id='2101' AND builtin_key='tenant_owner';
   INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id)
     SELECT '2201',id,'platform','' FROM platform_iam.flare_iam_roles WHERE scope_type='platform' AND builtin_key='platform_admin';
   INSERT INTO platform_iam.flare_auth_refresh_sessions(sid,user_id,refresh_hash,csrf_nonce,access_jti,access_expires_at)
     VALUES('11111111-1111-4111-8111-111111111111','2204',repeat('1',64),repeat('a',43),
            '22222222-2222-4222-8222-222222222222',public.ms_now()+600000);
   INSERT INTO platform_iam.flare_auth_session_revocations(jti,expires_at)
     SELECT access_jti,access_expires_at FROM platform_iam.flare_auth_refresh_sessions
     WHERE user_id='2204' AND revoked_at IS NULL") .await?;
    // The initial model already holds the role bindings, plugins and console schema.
    pass("BIND001");

    let original:Vec<String>=check(sqlx::query_scalar("SELECT p.code FROM platform_iam.flare_iam_role_permissions rp JOIN platform_iam.flare_iam_permissions p ON p.id=rp.permission_id WHERE role_id='2301' ORDER BY p.code")
    .fetch_all(&pool).await,"BIND custom grants unavailable")?;
    let signing = ed25519_dalek::SigningKey::from_bytes(&[8; 32]);
    let keys = IamKeys::ed25519("iam-1", signing.verifying_key().as_bytes());
    let mut tx = check(pool.begin().await, "BIND seed transaction failed")?;
    let mut fenced = check(
        RoleBundleTransaction::lock(&mut tx).await,
        "BIND seed fence failed",
    )?;
    check(
        store::seed_new_defaults(
            &mut fenced,
            &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
        )
        .await,
        "BIND defaults failed",
    )?;
    check(
        fenced.prepare_persisted(&keys, &Outbox, false).await,
        "BIND initial intent failed",
    )?;
    check(tx.commit().await, "BIND seed commit failed")?;
    let same:Vec<String>=check(sqlx::query_scalar("SELECT p.code FROM platform_iam.flare_iam_role_permissions rp JOIN platform_iam.flare_iam_permissions p ON p.id=rp.permission_id WHERE role_id='2301' ORDER BY p.code")
    .fetch_all(&pool).await,"BIND target grants unavailable")?;
    require(
        same == original,
        "BIND default seeding overwrote custom admin permissions",
    )?;
    pass("BIND002");

    let tenant = check(BindingScope::tenant("2101"), "BIND tenant invalid")?;
    let viewer:String=check(sqlx::query_scalar("SELECT id FROM platform_iam.flare_iam_roles WHERE tenant_id='2101' AND builtin_key='viewer'").fetch_one(&pool).await,"BIND viewer missing")?;
    let owner_role:String=check(sqlx::query_scalar("SELECT id FROM platform_iam.flare_iam_roles WHERE tenant_id='2101' AND builtin_key='tenant_owner'").fetch_one(&pool).await,"BIND owner role missing")?;
    let platform_role:String=check(sqlx::query_scalar("SELECT id FROM platform_iam.flare_iam_roles WHERE scope_type='platform' AND builtin_key='platform_admin'").fetch_one(&pool).await,"BIND platform role missing")?;
    let mut tx = check(pool.begin().await, "BIND authority transaction failed")?;
    let authority = check(
        store::staff_authority(&mut tx, "2203", &tenant).await,
        "BIND authority failed",
    )?;
    require(
        authority.role_ids == vec!["2301".to_string()]
            && !authority.permissions.contains("admin:dictionaries:delete")
            && authority.builtin_keys.contains("tenant_admin"),
        "BIND actual authority differs from preserved grants",
    )?;
    require(
        store::staff_authority(&mut tx, "2205", &tenant)
            .await
            .is_err(),
        "BIND cross-tenant authority leaked",
    )?;
    require(
        store::staff_authority(&mut tx, "2203", &BindingScope::Platform)
            .await
            .is_err(),
        "BIND tenant employee became platform staff",
    )?;
    // The host completes a tenant authority with the resources it owns, read in the same
    // transaction; a port that breaks its contract fails closed.
    let base = check(flare_admin::bootstrap::wire::iam::host(), "BIND host")?;
    let hosted = |resources: Arc<dyn TenantResources>| flare_admin_iam::api::IamHost {
        resources,
        ..base.clone()
    };
    let extended = check(
        store::extended_authority(
            &mut tx,
            &hosted(Arc::new(Owned(&["a", "b"]))),
            "2203",
            &tenant,
        )
        .await,
        "BIND extended authority failed",
    )?;
    require(
        extended.resource_ids == ["a", "b"] && extended.permissions == authority.permissions,
        "BIND extended authority lost the tenant's resources",
    )?;
    require(
        store::extended_authority(&mut tx, &base, "2203", &tenant)
            .await
            .is_ok_and(|a| a.resource_ids.is_empty()),
        "BIND no-op resources added ids",
    )?;
    require(
        store::extended_authority(
            &mut tx,
            &hosted(Arc::new(Owned(&["b", "a"]))),
            "2203",
            &tenant,
        )
        .await
        .is_err(),
        "BIND unsorted resources accepted",
    )?;
    // Host grants extend a tenant authority (never a platform one) and can veto assignment.
    let granting = flare_admin_iam::api::IamHost {
        grants: Arc::new(ExtraGrants(None)),
        ..base.clone()
    };
    require(
        store::extended_authority(&mut tx, &granting, "2203", &tenant)
            .await
            .is_ok_and(|a| a.permissions.contains("ext:op@2101") && a.resource_ids.is_empty()),
        "BIND host grants missing from the tenant authority",
    )?;
    require(
        store::staff_authority(&mut tx, "2203", &tenant)
            .await
            .is_ok_and(|a| !a.permissions.contains("ext:op@2101")),
        "BIND catalog authority read host grants",
    )?;
    require(
        store::extended_authority(&mut tx, &granting, "2201", &BindingScope::Platform)
            .await
            .is_ok_and(|a| !a.permissions.iter().any(|code| code.starts_with("ext:op"))),
        "BIND host grants extended a platform authority",
    )?;
    // A host cannot mint catalog or platform-only authority: the whole read is refused.
    for minted in [
        "admin:rbac:employees:assign_roles:manage",
        "platform",
        "platform:x",
    ] {
        let minting = flare_admin_iam::api::IamHost {
            grants: Arc::new(ExtraGrants(Some(minted))),
            ..base.clone()
        };
        require(
            store::extended_authority(&mut tx, &minting, "2203", &tenant)
                .await
                .is_err(),
            "BIND host grant minted a catalog or platform code",
        )?;
    }
    check(tx.rollback().await, "BIND authority rollback failed")?;
    let mut tx = check(pool.begin().await, "BIND veto transaction failed")?;
    let mut fenced = check(
        RoleBundleTransaction::lock(&mut tx).await,
        "BIND veto fence failed",
    )?;
    require(
        matches!(
            store::grant(
                &mut fenced,
                &granting,
                &actor("2202", Some("2101")),
                &tenant,
                "2204",
                &viewer,
                None
            )
            .await,
            Err(Error::Conflict(_))
        ),
        "BIND host veto ignored",
    )?;
    check(tx.rollback().await, "BIND veto rollback failed")?;
    pass("BIND003");

    let crypto = check(
        flare_admin::interface::http::iam::session::StaffKeys::from_signing_key("iam-1", &signing),
        "BIND signing fixture failed",
    )?;
    let identity = StaffSessionIdentity {
        sub: "2203".into(),
        tenant_id: Some("2101".into()),
        roles: authority.role_ids.clone(),
        resources: StaffResources::List(vec![]),
        perm_v: authority.permission_version as u64,
        must_change_password: false,
    };
    let token = check(
        crypto.signer.issue_at(
            identity,
            "33333333-3333-4333-8333-333333333333",
            "44444444-4444-4444-8444-444444444444",
            &"A".repeat(43),
            1000,
        ),
        "BIND real role signing failed",
    )?;
    let verified = check(
        crypto.verifier.verify_at(&token, 1001),
        "BIND real role verification failed",
    )?;
    require(
        verified.as_claims().roles == vec!["2301".to_string()],
        "BIND signed role IDs changed",
    )?;
    pass("BIND004");

    for sql in [
        format!(
            "INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) VALUES('2203','{platform_role}','platform','')"
        ),
        format!(
            "INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) VALUES('2204','{viewer}','tenant','2102')"
        ),
        format!("UPDATE platform_iam.flare_iam_roles SET tenant_id='2102' WHERE id='{owner_role}'"),
        format!(
            "INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) VALUES('2205','{viewer}','tenant','2101')"
        ),
        "UPDATE platform_iam.flare_iam_employees SET tenant_id='2101' WHERE id='2201'".to_string(),
    ] {
        rejected_sql(&pool, &sql).await?;
    }
    pass("BIND005");

    let before = dump(&pool).await?;
    for (actor_id, scope, subject, role) in [
        ("2203", tenant.clone(), "2204", "2302"),
        (
            "2203",
            BindingScope::tenant("2102").unwrap(),
            "2205",
            viewer.as_str(),
        ),
        ("2203", tenant.clone(), "2204", owner_role.as_str()),
        ("2204", tenant.clone(), "2204", viewer.as_str()),
    ] {
        let mut tx = check(pool.begin().await, "BIND deny transaction failed")?;
        let mut fenced = check(
            RoleBundleTransaction::lock(&mut tx).await,
            "BIND deny fence failed",
        )?;
        require(
            matches!(
                store::grant(
                    &mut fenced,
                    &flare_admin::bootstrap::wire::iam::host().unwrap(),
                    &actor(actor_id, Some("2101")),
                    &scope,
                    subject,
                    role,
                    None
                )
                .await,
                Err(Error::Forbidden)
            ),
            "BIND delegation or scope deny failed",
        )?;
        check(tx.rollback().await, "BIND deny rollback failed")?;
    }
    require(
        dump(&pool).await? == before,
        "BIND deny left a write or publication",
    )?;
    pass("BIND006");

    execute(&pool,"UPDATE platform_iam.flare_auth_refresh_sessions SET access_jti='55555555-5555-4555-8555-555555555555' WHERE user_id='2204'").await?;
    let before = dump(&pool).await?;
    let mut tx = check(pool.begin().await, "BIND grant transaction failed")?;
    let mut fenced = check(
        RoleBundleTransaction::lock(&mut tx).await,
        "BIND grant fence failed",
    )?;
    require(
        check(
            store::grant(
                &mut fenced,
                &flare_admin::bootstrap::wire::iam::host().unwrap(),
                &actor("2202", Some("2101")),
                &tenant,
                "2204",
                &viewer,
                None,
            )
            .await,
            "BIND grant failed",
        )?,
        "BIND grant did not change",
    )?;
    let intent = check(
        fenced.prepare_persisted(&keys, &Outbox, false).await,
        "BIND grant intent failed",
    )?;
    require(
        intent.changed() && dump(&pool).await? == before,
        "BIND grant escaped uncommitted UOW",
    )?;
    check(tx.commit().await, "BIND grant commit failed")?;
    let linked:bool=check(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.role_change_events o
   JOIN platform_iam.flare_role_bundle_state s ON s.version=o.version
   WHERE o.version=$1 AND EXISTS(SELECT 1 FROM jsonb_array_elements(o.payload->'roles') r WHERE r->>'role_id'=$2)
   AND o.payload->'revoked_session_jti' ? '55555555-5555-4555-8555-555555555555')")
   .bind(intent.version()).bind(&viewer).fetch_one(&pool).await,"BIND persisted grant unavailable")?;
    require(linked, "BIND binding/JTI/real role intent not atomic")?;
    pass("BIND007");

    let before = dump(&pool).await?;
    let mut tx = check(pool.begin().await, "BIND replay transaction failed")?;
    let mut fenced = check(
        RoleBundleTransaction::lock(&mut tx).await,
        "BIND replay fence failed",
    )?;
    require(
        !check(
            store::grant(
                &mut fenced,
                &flare_admin::bootstrap::wire::iam::host().unwrap(),
                &actor("2202", Some("2101")),
                &tenant,
                "2204",
                &viewer,
                None,
            )
            .await,
            "BIND replay failed",
        )?,
        "BIND replay allocated another binding",
    )?;
    require(
        !check(
            fenced.prepare_persisted(&keys, &Outbox, false).await,
            "BIND replay intent failed",
        )?
        .changed(),
        "BIND replay emitted duplicate intent",
    )?;
    check(tx.commit().await, "BIND replay commit failed")?;
    require(
        dump(&pool).await? == before,
        "BIND replay changed row IDs/time/state",
    )?;
    pass("BIND008");

    let mut tx = check(pool.begin().await, "BIND revoke transaction failed")?;
    let mut fenced = check(
        RoleBundleTransaction::lock(&mut tx).await,
        "BIND revoke fence failed",
    )?;
    require(
        check(
            store::revoke(
                &mut fenced,
                &actor("2202", Some("2101")),
                &tenant,
                "2204",
                &viewer,
            )
            .await,
            "BIND revoke failed",
        )?,
        "BIND revoke no change",
    )?;
    check(
        fenced.prepare_persisted(&keys, &Outbox, false).await,
        "BIND revoke intent failed",
    )?;
    check(tx.commit().await, "BIND revoke commit failed")?;
    let mut tx = check(pool.begin().await, "BIND revoke read failed")?;
    require(
        check(
            store::staff_authority(&mut tx, "2204", &tenant).await,
            "BIND revoke authority failed",
        )?
        .role_ids
        .is_empty(),
        "BIND revoked role still effective",
    )?;
    check(tx.rollback().await, "BIND revoke read rollback failed")?;
    let family:bool=check(sqlx::query_scalar("SELECT revoked_at IS NULL FROM platform_iam.flare_auth_refresh_sessions WHERE user_id='2204'").fetch_one(&pool).await,"BIND family missing")?;
    require(family, "BIND revoke destroyed refresh family")?;
    pass("BIND009");

    execute(&admin,"CREATE FUNCTION platform_iam.bind_fail() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RAISE EXCEPTION 'fixture'; END$$;
   CREATE TRIGGER bind_fail BEFORE INSERT ON platform_iam.role_change_events FOR EACH ROW EXECUTE FUNCTION platform_iam.bind_fail()").await?;
    let before = dump(&pool).await?;
    let mut tx = check(pool.begin().await, "BIND failure transaction failed")?;
    let mut fenced = check(
        RoleBundleTransaction::lock(&mut tx).await,
        "BIND failure fence failed",
    )?;
    check(
        store::grant(
            &mut fenced,
            &flare_admin::bootstrap::wire::iam::host().unwrap(),
            &actor("2202", Some("2101")),
            &tenant,
            "2204",
            &viewer,
            None,
        )
        .await,
        "BIND failure grant failed",
    )?;
    require(
        fenced
            .prepare_persisted(&keys, &Outbox, false)
            .await
            .is_err(),
        "BIND outbox fault hidden",
    )?;
    check(tx.rollback().await, "BIND failure rollback failed")?;
    require(
        dump(&pool).await? == before,
        "BIND fault left partial binding or JTI",
    )?;
    execute(&admin,"DROP TRIGGER bind_fail ON platform_iam.role_change_events; DROP FUNCTION platform_iam.bind_fail()").await?;
    pass("BIND010");

    execute(
        &pool,
        "INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id,expires_at)
   VALUES('2204','2302','tenant','2101',public.ms_now()-1)",
    )
    .await?;
    let mut tx = check(pool.begin().await, "BIND expiry read failed")?;
    require(
        check(
            store::staff_authority(&mut tx, "2204", &tenant).await,
            "BIND expiry authority failed",
        )?
        .role_ids
        .is_empty(),
        "BIND expired role effective",
    )?;
    let fenced = check(
        RoleBundleTransaction::lock(&mut tx).await,
        "BIND expiry fence failed",
    )?;
    let intent = check(
        fenced.prepare_persisted(&keys, &Outbox, true).await,
        "BIND expiry intent failed",
    )?;
    check(tx.commit().await, "BIND expiry commit failed")?;
    let hidden: bool = check(
        sqlx::query_scalar(
            "SELECT NOT EXISTS(SELECT 1 FROM platform_iam.role_change_events o,
   jsonb_array_elements(o.payload->'roles') r WHERE o.version=$1 AND r->>'role_id'='2302')",
        )
        .bind(intent.version())
        .fetch_one(&pool)
        .await,
        "BIND expiry bundle unavailable",
    )?;
    require(hidden, "BIND inactive/unbound role compiled")?;
    pass("BIND011");

    let before = dump(&pool).await?;
    let mut tx = check(pool.begin().await, "BIND owner transaction failed")?;
    let mut fenced = check(
        RoleBundleTransaction::lock(&mut tx).await,
        "BIND owner fence failed",
    )?;
    require(
        matches!(
            store::revoke(
                &mut fenced,
                &actor("2202", Some("2101")),
                &tenant,
                "2202",
                &owner_role
            )
            .await,
            Err(Error::Conflict(_))
        ),
        "BIND last owner removal accepted",
    )?;
    check(tx.rollback().await, "BIND owner rollback failed")?;
    require(dump(&pool).await? == before, "BIND owner deny mutated")?;
    rejected_sql(&pool,&format!("UPDATE platform_iam.role_bindings SET expires_at=public.ms_now()+60000 WHERE subject_id='2202' AND role_id='{owner_role}'")).await?;
    pass("BIND012");

    let mut tx = check(pool.begin().await, "BIND deadline transaction failed")?;
    let mut fenced = check(
        RoleBundleTransaction::lock(&mut tx).await,
        "BIND deadline fence failed",
    )?;
    let deadline: i64 = check(
        sqlx::query_scalar("SELECT public.ms_now()+60000")
            .fetch_one(&mut **fenced.transaction())
            .await,
        "BIND deadline unavailable",
    )?;
    check(
        store::grant(
            &mut fenced,
            &flare_admin::bootstrap::wire::iam::host().unwrap(),
            &actor("2202", Some("2101")),
            &tenant,
            "2204",
            "2303",
            Some(deadline),
        )
        .await,
        "BIND timed grant failed",
    )?;
    check(
        fenced.prepare_persisted(&keys, &Outbox, false).await,
        "BIND timed intent failed",
    )?;
    check(tx.commit().await, "BIND timed commit failed")?;
    let mut tx = check(pool.begin().await, "BIND deadline read failed")?;
    let authority = check(
        store::staff_authority(&mut tx, "2204", &tenant).await,
        "BIND deadline authority failed",
    )?;
    require(
        authority.role_ids == vec!["2303".to_string()]
            && authority.earliest_expiry_ms == Some(deadline),
        "BIND deadline or real ID changed",
    )?;
    check(tx.rollback().await, "BIND deadline rollback failed")?;
    pass("BIND013");

    let before = dump(&pool).await?;
    let mut blocker = check(admin.begin().await, "BIND blocker failed")?;
    // Holding the outbox makes the publication wait after the grant is written.
    check(
        sqlx::query("LOCK TABLE platform_iam.role_change_events IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *blocker)
            .await,
        "BIND outbox blocker failed",
    )?;
    let scope = tenant.clone();
    let cancel_actor = actor("2202", Some("2101"));
    let cancel_keys = keys.clone();
    let cancel_viewer = viewer.clone();
    let task = tokio::spawn(async move {
        // A pooled connection: a port-calling grant needs an owned ('static) transaction.
        let options: sqlx::postgres::PgConnectOptions = runtime_url.parse()?;
        let conn = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect_with(options.application_name("bind-cancel"))
            .await?;
        let mut tx = conn.begin().await?;
        let mut fenced = RoleBundleTransaction::lock(&mut tx)
            .await
            .map_err(|_| sqlx::Error::Protocol("BIND fence".into()))?;
        store::grant(
            &mut fenced,
            &flare_admin::bootstrap::wire::iam::host().unwrap(),
            &cancel_actor,
            &scope,
            "2204",
            &cancel_viewer,
            None,
        )
        .await
        .map_err(|_| sqlx::Error::Protocol("BIND grant".into()))?;
        fenced
            .prepare_persisted(&cancel_keys, &Outbox, false)
            .await
            .map_err(|_| sqlx::Error::Protocol("BIND prepare".into()))?;
        tx.commit().await
    });
    let waiting=tokio::time::timeout(Duration::from_secs(3),async {
   loop { let pid:Option<i32>=sqlx::query_scalar("SELECT pid FROM pg_stat_activity WHERE datname=current_database() AND application_name='bind-cancel' AND wait_event='relation'").fetch_optional(&admin).await?;
     if let Some(pid)=pid {return Ok::<_,sqlx::Error>(pid);} tokio::time::sleep(Duration::from_millis(10)).await; }
 }).await;
    task.abort();
    require(
        task.await.is_err_and(|e| e.is_cancelled()),
        "BIND cancel join failed",
    )?;
    let pid = check(
        check(waiting, "BIND actual waiter absent")?,
        "BIND waiter query failed",
    )?;
    check(blocker.rollback().await, "BIND blocker release failed")?;
    check(
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE pid=$1)",
                )
                .bind(pid)
                .fetch_one(&admin)
                .await?;
                if !exists {
                    return Ok::<_, sqlx::Error>(());
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await,
        "BIND cancelled backend retained",
    )?
    .map_err(|_| "BIND retirement query failed")?;
    require(
        dump(&pool).await? == before,
        "BIND cancellation left partial binding/state",
    )?;
    pass("BIND014");
    // The role definition can stay identical when another subject already holds
    // it. A REAL binding mutation still needs a new durable version/intent.
    let mut tx = check(pool.begin().await, "BIND shared-role transaction failed")?;
    let mut fenced = check(
        RoleBundleTransaction::lock(&mut tx).await,
        "BIND shared-role fence failed",
    )?;
    check(
        store::grant(
            &mut fenced,
            &flare_admin::bootstrap::wire::iam::host().unwrap(),
            &actor("2202", Some("2101")),
            &tenant,
            "2203",
            &viewer,
            None,
        )
        .await,
        "BIND shared-role initial grant failed",
    )?;
    check(
        fenced.prepare_persisted(&keys, &Outbox, false).await,
        "BIND shared-role initial intent failed",
    )?;
    check(tx.commit().await, "BIND shared-role initial commit failed")?;
    let old:(String,i64)=check(sqlx::query_as("SELECT content_hash,version FROM platform_iam.flare_role_bundle_state WHERE singleton=1")
        .fetch_one(&pool).await,"BIND shared-role baseline failed")?;
    let mut tx = check(
        pool.begin().await,
        "BIND shared-role second transaction failed",
    )?;
    let mut fenced = check(
        RoleBundleTransaction::lock(&mut tx).await,
        "BIND shared-role second fence failed",
    )?;
    require(
        check(
            store::grant(
                &mut fenced,
                &flare_admin::bootstrap::wire::iam::host().unwrap(),
                &actor("2202", Some("2101")),
                &tenant,
                "2204",
                &viewer,
                None,
            )
            .await,
            "BIND shared-role second grant failed",
        )?,
        "BIND shared-role grant was not a change",
    )?;
    let intent = check(
        fenced.prepare_persisted(&keys, &Outbox, false).await,
        "BIND shared-role second intent failed",
    )?;
    require(
        intent.changed(),
        "BIND identical definition lost binding intent",
    )?;
    check(tx.commit().await, "BIND shared-role second commit failed")?;
    let new:(String,i64)=check(sqlx::query_as("SELECT content_hash,version FROM platform_iam.flare_role_bundle_state WHERE singleton=1")
        .fetch_one(&pool).await,"BIND shared-role result failed")?;
    require(
        new.0 == old.0 && new.1 > old.1,
        "BIND shared-role test did not hold definition constant",
    )?;
    pass("BIND015");

    let before = dump(&pool).await?;
    let mut tx = check(pool.begin().await, "BIND legacy-mix transaction failed")?;
    let mut fenced = check(
        RoleBundleTransaction::lock(&mut tx).await,
        "BIND legacy-mix fence failed",
    )?;
    check(
        store::grant(
            &mut fenced,
            &flare_admin::bootstrap::wire::iam::host().unwrap(),
            &actor("2202", Some("2101")),
            &tenant,
            "2204",
            "2302",
            None,
        )
        .await,
        "BIND legacy-mix grant failed",
    )?;
    let prepared = check(
        fenced.prepare(&keys, &Outbox, false).await,
        "BIND current persisted bundle preparation failed",
    )?;
    require(
        prepared.changed(),
        "BIND persisted mutation lost publication intent",
    )?;
    check(tx.rollback().await, "BIND legacy-mix rollback failed")?;
    require(
        dump(&pool).await? == before,
        "BIND borrowed rollback left partial effects",
    )?;
    pass("BIND016");

    // These are owning IAM adapter calls with actual refresh-family rows and
    // both real verifiers. No HTTP, browser, installed Gateway or SLO claim.
    let password = "binding-local-fixture-password";
    let hash = check(
        flare_admin_iam::api::hash_password(password).await,
        "BIND test password hash failed",
    )?;
    check(
        sqlx::query("UPDATE platform_iam.flare_iam_employees SET password_hash=$1 WHERE id='2204'")
            .bind(hash)
            .execute(&pool)
            .await,
        "BIND test credential preparation failed",
    )?;
    let sessions = Arc::new(flare_admin_iam::api::BoundStaffSessions::new(
        pool.clone(),
        crypto.signer.clone(),
        keys.clone(),
        Arc::new(Outbox),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    ));
    let before = dump(&pool).await?;
    for (tenant_id, presented) in [
        (Some("2102"), password),
        (None, password),
        (Some("2101"), "wrong-fixture-password"),
    ] {
        require(
            matches!(
                sessions
                    .login("2204", tenant_id, presented, "fixture-attempt")
                    .await,
                Err(Error::Unauthorized)
            ),
            "BIND login used stale realm or password",
        )?;
    }
    require(
        dump(&pool).await? == before,
        "BIND failed login wrote sessions",
    )?;
    let first = check(
        sessions
            .login("2204", Some("2101"), password, "fixture-attempt")
            .await,
        "BIND authoritative login failed",
    )?;
    let claims = check(
        crypto.verifier.verify_at(
            &first.access,
            first.refresh_lifetime.created_at_ms() as u64 / 1000,
        ),
        "BIND IAM bound session verification failed",
    )?;
    let c = claims.as_claims();
    require(
        c.roles == first.identity.roles
            && c.roles.contains(&"2303".to_string())
            && c.roles.contains(&viewer)
            && c.roles
                .iter()
                .all(|id| id.bytes().all(|b| b.is_ascii_digit()))
            && c.exp * 1000 == first.access_expires_at_ms as u64
            && c.exp * 1000 <= deadline as u64
            && c.exp - c.iat < 900,
        "BIND login used virtual IDs or exceeded binding deadline",
    )?;
    let persisted:(String,i64)=check(sqlx::query_as("SELECT access_jti,access_expires_at FROM platform_iam.flare_auth_refresh_sessions WHERE sid=$1")
        .bind(&first.sid).fetch_one(&pool).await, "BIND login record missing")?;
    require(
        persisted.0 == c.jti && persisted.1 == first.access_expires_at_ms,
        "BIND JWT and persisted access deadline differ",
    )?;
    pass("BIND017");

    execute(&pool,"UPDATE platform_iam.role_bindings SET expires_at=public.ms_now()-1 WHERE subject_id='2204' AND role_id='2303'").await?;
    let second = check(
        sessions
            .rotate(&first.refresh, &first.csrf, Some("2101"))
            .await,
        "BIND expired-role refresh failed",
    )?;
    require(
        !second.identity.roles.contains(&"2303".to_string())
            && second.identity.roles.contains(&viewer),
        "BIND refresh copied old role claim",
    )?;
    require(
        crypto.verifier.verify_at(&first.access, c.exp).is_err(),
        "BIND expiry accepted by the verifier",
    )?;
    let before = dump(&pool).await?;
    require(
        matches!(
            sessions
                .rotate(&first.refresh, &first.csrf, Some("2101"))
                .await,
            Err(Error::Unauthorized)
        ),
        "BIND consumed refresh replay accepted",
    )?;
    require(
        dump(&pool).await? == before,
        "BIND refresh replay mutated family",
    )?;
    pass("BIND018");

    execute(&pool,r#"UPDATE platform_iam.flare_iam_employees SET attrs='{"must_change_password":true}' WHERE id='2204'"#).await?;
    let forced = check(
        sessions
            .login("2204", Some("2101"), password, "fixture-attempt")
            .await,
        "BIND forced-password login failed",
    )?;
    require(
        forced.identity.must_change_password
            && forced.identity.roles.is_empty()
            && forced.permissions.is_empty()
            && matches!(forced.identity.resources,StaffResources::List(ref resources) if resources.is_empty()),
        "BIND forced-password scope retained capabilities",
    )?;
    execute(
        &pool,
        "UPDATE platform_iam.flare_iam_employees SET attrs='{}' WHERE id='2204'",
    )
    .await?;
    pass("BIND019");

    let (a, b) = tokio::join!(
        sessions.rotate(&second.refresh, &second.csrf, Some("2101")),
        sessions.rotate(&second.refresh, &second.csrf, Some("2101"))
    );
    require(
        a.is_ok() != b.is_ok(),
        "BIND refresh CAS did not have exactly one winner",
    )?;
    let cas = match (a, b) {
        (Ok(session), Err(Error::Unauthorized)) | (Err(Error::Unauthorized), Ok(session)) => {
            session
        }
        _ => return Err("BIND refresh CAS wrong loser category"),
    };
    let generation: i64 = check(
        sqlx::query_scalar(
            "SELECT generation FROM platform_iam.flare_auth_refresh_sessions WHERE sid=$1",
        )
        .bind(&cas.sid)
        .fetch_one(&pool)
        .await,
        "BIND CAS family missing",
    )?;
    require(generation == 2, "BIND refresh CAS advanced more than once")?;
    pass("BIND020");

    let changed_password = "changed-local-fixture-password";
    let changed_hash = check(
        flare_admin_iam::api::hash_password(changed_password).await,
        "BIND changed hash failed",
    )?;
    let mut blocked = check(pool.begin().await, "BIND password race transaction failed")?;
    let mut fence = check(
        RoleBundleTransaction::lock(&mut blocked).await,
        "BIND password race fence failed",
    )?;
    let waiter = {
        let sessions = sessions.clone();
        tokio::spawn(async move {
            sessions
                .login("2204", Some("2101"), password, "fixture-attempt")
                .await
        })
    };
    publisher_waiter(&admin).await?;
    check(
        sqlx::query("UPDATE platform_iam.flare_iam_employees SET password_hash=$1 WHERE id='2204'")
            .bind(changed_hash)
            .execute(&mut **fence.transaction())
            .await,
        "BIND locked credential change failed",
    )?;
    check(
        fence.prepare_persisted(&keys, &Outbox, false).await,
        "BIND credential revocation intent failed",
    )?;
    check(
        blocked.commit().await,
        "BIND credential change commit failed",
    )?;
    require(
        matches!(
            check(waiter.await, "BIND credential waiter panicked")?,
            Err(Error::Unauthorized)
        ),
        "BIND waited login used old password",
    )?;
    pass("BIND021");

    let mut blocked = check(pool.begin().await, "BIND realm race transaction failed")?;
    let mut fence = check(
        RoleBundleTransaction::lock(&mut blocked).await,
        "BIND realm race fence failed",
    )?;
    let waiter = {
        let sessions = sessions.clone();
        tokio::spawn(async move {
            sessions
                .login("2204", Some("2101"), changed_password, "fixture-attempt")
                .await
        })
    };
    publisher_waiter(&admin).await?;
    check(
        store::revoke(
            &mut fence,
            &actor("2202", Some("2101")),
            &tenant,
            "2204",
            &viewer,
        )
        .await,
        "BIND old-realm viewer removal failed",
    )?;
    check(
        store::revoke(
            &mut fence,
            &actor("2202", Some("2101")),
            &tenant,
            "2204",
            "2303",
        )
        .await,
        "BIND old-realm timed removal failed",
    )?;
    // Expired bindings are ineffective, but still persisted and scoped. A realm
    // move must explicitly remove those too rather than bypassing the DB guard.
    check(
        store::revoke(
            &mut fence,
            &actor("2202", Some("2101")),
            &tenant,
            "2204",
            "2302",
        )
        .await,
        "BIND old-realm expired removal failed",
    )?;
    execute_in(
        fence.transaction(),
        "UPDATE platform_iam.flare_iam_employees SET tenant_id='2102' WHERE id='2204'",
    )
    .await?;
    check(
        fence.prepare_persisted(&keys, &Outbox, false).await,
        "BIND realm intent failed",
    )?;
    check(blocked.commit().await, "BIND realm commit failed")?;
    require(
        matches!(
            check(waiter.await, "BIND realm waiter panicked")?,
            Err(Error::Unauthorized)
        ),
        "BIND login retained original realm",
    )?;
    execute(
        &pool,
        "UPDATE platform_iam.flare_iam_employees SET tenant_id='2101' WHERE id='2204'",
    )
    .await?;
    pass("BIND022");

    let mut restored = check(pool.begin().await, "BIND realm fixture restore failed")?;
    let mut fence = check(
        RoleBundleTransaction::lock(&mut restored).await,
        "BIND realm fixture restore fence failed",
    )?;
    check(
        store::grant(
            &mut fence,
            &flare_admin::bootstrap::wire::iam::host().unwrap(),
            &actor("2202", Some("2101")),
            &tenant,
            "2204",
            &viewer,
            None,
        )
        .await,
        "BIND realm fixture viewer restore failed",
    )?;
    check(
        fence.prepare_persisted(&keys, &Outbox, false).await,
        "BIND realm fixture intent failed",
    )?;
    check(
        restored.commit().await,
        "BIND realm fixture restore commit failed",
    )?;

    let old = check(
        sessions
            .login("2204", Some("2101"), changed_password, "fixture-attempt")
            .await,
        "BIND revoke-race login failed",
    )?;
    let mut blocked = check(pool.begin().await, "BIND refresh race transaction failed")?;
    let mut fence = check(
        RoleBundleTransaction::lock(&mut blocked).await,
        "BIND refresh race fence failed",
    )?;
    let waiter = {
        let sessions = sessions.clone();
        let refresh = old.refresh;
        let csrf = old.csrf;
        tokio::spawn(async move { sessions.rotate(&refresh, &csrf, Some("2101")).await })
    };
    publisher_waiter(&admin).await?;
    require(
        check(
            store::revoke(
                &mut fence,
                &actor("2202", Some("2101")),
                &tenant,
                "2204",
                &viewer,
            )
            .await,
            "BIND concurrent withdrawal failed",
        )?,
        "BIND withdrawal was not a change",
    )?;
    check(
        fence.prepare_persisted(&keys, &Outbox, false).await,
        "BIND withdrawal intent failed",
    )?;
    check(blocked.commit().await, "BIND withdrawal commit failed")?;
    require(
        matches!(
            check(waiter.await, "BIND refresh waiter panicked")?,
            Err(Error::Unauthorized)
        ),
        "BIND last-role withdrawal must reject refresh",
    )?;
    pass("BIND023");
    let mut restored = check(pool.begin().await, "BIND restore before fault")?;
    let mut fence = check(
        RoleBundleTransaction::lock(&mut restored).await,
        "BIND restore fence",
    )?;
    check(
        store::grant(
            &mut fence,
            &flare_admin::bootstrap::wire::iam::host().unwrap(),
            &actor("2202", Some("2101")),
            &tenant,
            "2204",
            &viewer,
            None,
        )
        .await,
        "BIND restore viewer",
    )?;
    check(
        fence.prepare_persisted(&keys, &Outbox, false).await,
        "BIND restore publication",
    )?;
    check(restored.commit().await, "BIND restore commit")?;
    let restored_session = check(
        sessions
            .login("2204", Some("2101"), changed_password, "fixture-attempt")
            .await,
        "BIND restored login",
    )?;

    execute(&admin,"CREATE FUNCTION platform_iam.bind_fail() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RAISE EXCEPTION 'fixture'; END$$;
        CREATE TRIGGER bind_fail BEFORE INSERT ON platform_iam.role_change_events FOR EACH ROW EXECUTE FUNCTION platform_iam.bind_fail()").await?;
    let before = dump(&pool).await?;
    require(
        matches!(
            sessions
                .rotate(
                    &restored_session.refresh,
                    &restored_session.csrf,
                    Some("2101")
                )
                .await,
            Err(Error::Unavailable)
        ),
        "BIND refresh hid publication failure",
    )?;
    require(
        dump(&pool).await? == before,
        "BIND refresh fault left hash/generation/JTI or intent",
    )?;
    execute(&admin,"DROP TRIGGER bind_fail ON platform_iam.role_change_events; DROP FUNCTION platform_iam.bind_fail()").await?;
    pass("BIND024");

    let mut blocked = check(pool.begin().await, "BIND expiry race transaction failed")?;
    let mut fence = check(
        RoleBundleTransaction::lock(&mut blocked).await,
        "BIND expiry race fence failed",
    )?;
    check(
        store::grant(
            &mut fence,
            &flare_admin::bootstrap::wire::iam::host().unwrap(),
            &actor("2202", Some("2101")),
            &tenant,
            "2204",
            "2303",
            None,
        )
        .await,
        "BIND expiry race grant failed",
    )?;
    execute_in(fence.transaction(),"UPDATE platform_iam.role_bindings SET expires_at=public.ms_now()+500 WHERE subject_id='2204' AND role_id='2303'").await?;
    let waiter = {
        let sessions = sessions.clone();
        tokio::spawn(async move {
            sessions
                .login("2204", Some("2101"), changed_password, "fixture-attempt")
                .await
        })
    };
    publisher_waiter(&admin).await?;
    check(
        sqlx::query("SELECT pg_sleep(0.7)")
            .execute(&mut **fence.transaction())
            .await,
        "BIND expiry wait failed",
    )?;
    check(
        fence.prepare_persisted(&keys, &Outbox, false).await,
        "BIND expiry intent failed",
    )?;
    check(blocked.commit().await, "BIND expiry commit failed")?;
    let expired = check(
        check(waiter.await, "BIND expiry waiter panicked")?,
        "BIND expiry login failed",
    )?;
    require(
        !expired.identity.roles.contains(&"2303".to_string())
            && expired.identity.roles.contains(&viewer),
        "BIND waited login used pre-expiry role snapshot",
    )?;
    pass("BIND025");

    execute(&admin,"CREATE FUNCTION platform_iam.bind_session_fail() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RAISE EXCEPTION 'fixture'; END$$;
        CREATE TRIGGER bind_session_fail BEFORE INSERT ON platform_iam.flare_auth_refresh_sessions FOR EACH ROW EXECUTE FUNCTION platform_iam.bind_session_fail()").await?;
    let before = dump(&pool).await?;
    require(
        matches!(
            sessions
                .login("2204", Some("2101"), changed_password, "fixture-attempt")
                .await,
            Err(Error::Unavailable)
        ),
        "BIND session write failure exposed a token",
    )?;
    require(
        dump(&pool).await? == before,
        "BIND failed session left committed effects",
    )?;
    execute(&admin,"DROP TRIGGER bind_session_fail ON platform_iam.flare_auth_refresh_sessions; DROP FUNCTION platform_iam.bind_session_fail()").await?;
    pass("BIND026");
    execute(
        &pool,
        "INSERT INTO platform_iam.flare_iam_roles(id,tenant_id,code,name)
        SELECT (250000+n)::text,'2101','binding-cap-'||n,'fixture' FROM generate_series(1,129) n;
        INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id)
        SELECT '2204',(250000+n)::text,'tenant','2101' FROM generate_series(1,127) n",
    )
    .await?;
    let before = dump(&pool).await?;
    let mut capped = check(pool.begin().await, "BIND token-cap transaction failed")?;
    let mut fence = check(
        RoleBundleTransaction::lock(&mut capped).await,
        "BIND token-cap fence failed",
    )?;
    require(
        matches!(store::grant(&mut fence, &flare_admin::bootstrap::wire::iam::host().unwrap(),&actor("2202",Some("2101")),&tenant,"2204","250129",None).await,
        Err(Error::Validation(message)) if message=="staff role count exceeds token contract"),
        "BIND 129th active role accepted",
    )?;
    check(capped.rollback().await, "BIND token-cap rollback failed")?;
    require(
        dump(&pool).await? == before,
        "BIND token-cap refusal mutated source/intent",
    )?;
    pass("BIND027");
    let _id_lease = check(
        flare_admin_iam::api::initialize(pool.clone()).await,
        "BIND current ID lease",
    )?;
    pool.close().await;
    admin.close().await;
    Ok(())
}
async fn execute_in(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, sql: &str) -> Check<()> {
    check(
        sqlx::raw_sql(sql).execute(&mut **tx).await,
        "BIND borrowed fixture SQL failed",
    )?;
    Ok(())
}
#[tokio::test]
#[ignore = "owned initialized nonce DB"]
async fn role_bindings_target_real_pg() {
    if let Err(id) = run().await {
        panic!("{id}");
    }
}

/// Owns the listed resources for tenant 2101, after reading that tenant in the caller's snapshot.
struct Owned(&'static [&'static str]);
#[async_trait::async_trait]
impl TenantResources for Owned {
    async fn owned_by(
        &self,
        tx: &mut InTx<'_>,
        tenant: &str,
    ) -> flare_admin_kernel::api::Result<Vec<String>> {
        let known: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM platform_catalog_read.tenants WHERE id=$1)",
        )
        .bind(tenant)
        .fetch_one(&mut **tx.transaction())
        .await
        .map_err(|_| Error::Unavailable)?;
        Ok(if known && tenant == "2101" {
            self.0.iter().map(|id| id.to_string()).collect()
        } else {
            Vec::new()
        })
    }
    async fn owner(
        &self,
        _tx: &mut InTx<'_>,
        _resource: &str,
    ) -> flare_admin_kernel::api::Result<Option<String>> {
        Ok(None)
    }
}

/// Grants one extra code per tenant to any bound role and refuses to let anyone assign a role.
/// `None`: one extension code per tenant; `Some(code)`: exactly that code.
struct ExtraGrants(Option<&'static str>);
#[async_trait::async_trait]
impl RoleGrants for ExtraGrants {
    async fn codes(
        &self,
        _tx: &mut InTx<'_>,
        tenant: &str,
        roles: &[String],
    ) -> flare_admin_kernel::api::Result<BTreeSet<String>> {
        Ok(if roles.is_empty() {
            BTreeSet::new()
        } else {
            BTreeSet::from([self
                .0
                .map_or_else(|| format!("ext:op@{tenant}"), str::to_owned)])
        })
    }
    async fn check_assignable(
        &self,
        tx: &mut InTx<'_>,
        role: &str,
        assigner: &StaffAuthority,
    ) -> flare_admin_kernel::api::Result<()> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM platform_iam.flare_iam_roles WHERE id=$1)",
        )
        .bind(role)
        .fetch_one(&mut **tx.transaction())
        .await
        .map_err(|_| Error::Unavailable)?;
        if exists && !assigner.role_ids.is_empty() {
            return Err(Error::Conflict("extra grants are not delegable".into()));
        }
        Ok(())
    }
}
