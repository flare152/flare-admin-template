use flare_admin_iam::api::permission_catalog::{
    CatalogControlledTransition, CatalogMetadataRotation, CatalogRotationOutcome,
    CatalogRouteDelta, CatalogRouteEntry, apply_controlled_transition, rotate_metadata,
};
use serde_json::json;
use sqlx::PgPool;

fn route_entry(method: &str, path: &str, permission: &str, write: bool) -> CatalogRouteEntry {
    CatalogRouteEntry {
        method: method.into(),
        path: path.into(),
        permission: permission.into(),
        platform_only: false,
        rpc: format!("/example.v1.Service/{method}"),
        surface: "gateway".into(),
        write,
    }
}

fn build_catalog_doc(source_sha: &str, routes: &[CatalogRouteEntry]) -> &'static str {
    let doc = json!({
        "schema": "flare.admin.permissions/v1",
        "version": 1,
        "source_files": { "admin.openapi.json": source_sha },
        "permissions": [
            { "code": "app:items:read", "read_only": true, "platform_only": false },
            { "code": "app:items:write", "read_only": false, "platform_only": false },
            { "code": "platform:system:manage", "read_only": false, "platform_only": true }
        ],
        "routes": routes,
        "builtin_roles": [
            {
                "key": "platform_admin",
                "name": "Platform Admin",
                "scope_type": "platform",
                "restrict_to_pool": false,
                "allow": [{ "kind": "read" }],
                "deny": []
            },
            {
                "key": "tenant_operator",
                "name": "Tenant Operator",
                "scope_type": "tenant",
                "restrict_to_pool": true,
                "allow": [{ "kind": "read" }],
                "deny": []
            }
        ],
        "retired_codes": [],
        "platform_only_roots": ["platform"]
    });
    Box::leak(doc.to_string().into_boxed_str())
}

struct TestTransitions {
    prev_doc: &'static str,
    prev_source_next_doc: &'static str,
    target_doc: &'static str,
    forward: CatalogControlledTransition,
    rollback: CatalogControlledTransition,
    metadata_only: CatalogMetadataRotation,
}

fn build_test_transitions() -> TestTransitions {
    let keep = route_entry("GET", "/admin/v1/items", "app:items:read", false);
    let legacy = route_entry("PATCH", "/admin/v1/legacy", "app:items:write", true);
    let added = route_entry("PUT", "/admin/v1/v2/items", "app:items:write", true);

    let prev_doc = build_catalog_doc("sha-prev-01", &[keep.clone(), legacy.clone()]);
    let prev_source_next_doc = build_catalog_doc("sha-prev-02", &[keep.clone(), legacy.clone()]);
    let target_doc = build_catalog_doc("sha-target-01", &[keep, added.clone()]);

    let delta = CatalogRouteDelta {
        added: vec![added],
        removed: vec![legacy],
    };
    let forward = CatalogControlledTransition::parse(prev_doc, target_doc, &delta)
        .expect("forward controlled transition must parse");
    let rollback = CatalogControlledTransition::rollback(target_doc, prev_doc, &delta)
        .expect("rollback controlled transition must parse");
    let metadata_only = CatalogMetadataRotation::parse(prev_doc, prev_source_next_doc)
        .expect("source-only metadata rotation must parse");

    TestTransitions {
        prev_doc,
        prev_source_next_doc,
        target_doc,
        forward,
        rollback,
        metadata_only,
    }
}

async fn connect_and_seed_minimal_iam(active_digest: &str, synced_at: i64) -> PgPool {
    let url = std::env::var("FLARE_IAM_PG_TEST_URL")
        .expect("FLARE_IAM_PG_TEST_URL must point to an owned isolated PG16 database");
    let pool = PgPool::connect(&url)
        .await
        .expect("connect owned isolated PG16 database");

    sqlx::raw_sql(
        r#"
        CREATE SCHEMA IF NOT EXISTS platform_iam;
        CREATE OR REPLACE FUNCTION public.ms_now() RETURNS bigint
        LANGUAGE sql AS $$ SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint $$;

        DROP TABLE IF EXISTS platform_iam.flare_iam_role_permissions;
        DROP TABLE IF EXISTS platform_iam.tenant_permissions;
        DROP TABLE IF EXISTS platform_iam.flare_iam_roles;
        DROP TABLE IF EXISTS platform_iam.flare_iam_permissions;
        DROP TABLE IF EXISTS platform_iam.builtin_roles;
        DROP TABLE IF EXISTS platform_iam.catalog_state;

        CREATE TABLE platform_iam.builtin_roles (
            key varchar(64) PRIMARY KEY,
            scope_type text NOT NULL
        );
        CREATE TABLE platform_iam.catalog_state (
            singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
            catalog_sha256 text NOT NULL,
            synced_at bigint NOT NULL
        );
        CREATE TABLE platform_iam.flare_iam_permissions (
            id varchar(20) PRIMARY KEY,
            code varchar(128) NOT NULL UNIQUE,
            name varchar(128) NOT NULL,
            resource_type varchar(16) NOT NULL DEFAULT 'api',
            visible boolean NOT NULL DEFAULT false
        );
        CREATE TABLE platform_iam.flare_iam_roles (
            id varchar(20) PRIMARY KEY,
            tenant_id varchar(20),
            scope_type text NOT NULL
        );
        CREATE TABLE platform_iam.flare_iam_role_permissions (
            role_id varchar(20) NOT NULL,
            permission_id varchar(20) NOT NULL,
            PRIMARY KEY (role_id, permission_id)
        );
        CREATE TABLE platform_iam.tenant_permissions (
            tenant_id varchar(20) NOT NULL,
            permission_id varchar(20) NOT NULL,
            PRIMARY KEY (tenant_id, permission_id)
        );
        "#,
    )
    .execute(&pool)
    .await
    .expect("bootstrap minimal platform_iam schema");

    sqlx::query(
        "INSERT INTO platform_iam.builtin_roles(key, scope_type)
         VALUES ('platform_admin', 'platform'), ('tenant_operator', 'tenant')",
    )
    .execute(&pool)
    .await
    .expect("seed builtin roles");

    sqlx::query(
        "INSERT INTO platform_iam.flare_iam_permissions(id, code, name, resource_type, visible)
         VALUES
           ('1', 'app:items:read', 'app:items:read', 'api', false),
           ('2', 'app:items:write', 'app:items:write', 'api', false),
           ('3', 'platform:system:manage', 'platform:system:manage', 'api', false)",
    )
    .execute(&pool)
    .await
    .expect("seed permissions");

    sqlx::query(
        "INSERT INTO platform_iam.catalog_state(singleton, catalog_sha256, synced_at)
         VALUES (true, $1, $2)",
    )
    .bind(active_digest)
    .bind(synced_at)
    .execute(&pool)
    .await
    .expect("seed catalog state");

    sqlx::query(
        "INSERT INTO platform_iam.flare_iam_roles(id, tenant_id, scope_type)
         VALUES ('100', 't1', 'tenant')",
    )
    .execute(&pool)
    .await
    .expect("seed tenant role");

    sqlx::query(
        "INSERT INTO platform_iam.tenant_permissions(tenant_id, permission_id)
         VALUES ('t1', '1')",
    )
    .execute(&pool)
    .await
    .expect("seed valid tenant pool");

    sqlx::query(
        "INSERT INTO platform_iam.flare_iam_role_permissions(role_id, permission_id)
         VALUES ('100', '1')",
    )
    .execute(&pool)
    .await
    .expect("seed valid tenant grant");

    pool
}

async fn read_state_snapshot(
    pool: &PgPool,
) -> (String, i64, Vec<(String, String)>, Vec<(String, String)>) {
    let (digest, synced_at): (String, i64) = sqlx::query_as(
        "SELECT catalog_sha256, synced_at FROM platform_iam.catalog_state WHERE singleton",
    )
    .fetch_one(pool)
    .await
    .expect("read catalog_state");
    let grants: Vec<(String, String)> = sqlx::query_as(
        "SELECT role_id, permission_id FROM platform_iam.flare_iam_role_permissions ORDER BY role_id, permission_id",
    )
    .fetch_all(pool)
    .await
    .expect("read role grants");
    let pools: Vec<(String, String)> = sqlx::query_as(
        "SELECT tenant_id, permission_id FROM platform_iam.tenant_permissions ORDER BY tenant_id, permission_id",
    )
    .fetch_all(pool)
    .await
    .expect("read tenant pools");
    (digest, synced_at, grants, pools)
}

#[test]
fn transition_and_rollback_fixtures_parse_with_exact_allowlist() {
    let fixtures = build_test_transitions();
    assert_ne!(fixtures.prev_doc, fixtures.target_doc);
    assert_ne!(fixtures.prev_doc, fixtures.prev_source_next_doc);
    assert_eq!(
        fixtures.forward.target_digest(),
        fixtures.rollback.previous_digest()
    );
    assert_eq!(
        fixtures.forward.previous_digest(),
        fixtures.rollback.target_digest()
    );
    assert_eq!(
        fixtures.metadata_only.previous_digest(),
        fixtures.forward.previous_digest()
    );
}

#[tokio::test]
#[ignore = "requires fresh owned PG16 DB via FLARE_IAM_PG_TEST_URL"]
async fn forward_already_current_enforces_tenant_assignments_under_lock() {
    let fixtures = build_test_transitions();
    let pool =
        connect_and_seed_minimal_iam(fixtures.forward.target_digest(), 1_700_000_000_001).await;

    // 1. Valid tenant assignment at target digest -> idempotent AlreadyCurrent with zero writes.
    let before_valid = read_state_snapshot(&pool).await;
    let mut tx = pool.begin().await.expect("begin valid forward replay");
    let outcome = apply_controlled_transition(&mut tx, &fixtures.forward)
        .await
        .expect("valid AlreadyCurrent must succeed");
    assert_eq!(outcome, CatalogRotationOutcome::AlreadyCurrent);
    tx.commit().await.expect("commit no-op replay");
    assert_eq!(read_state_snapshot(&pool).await, before_valid);

    // 2. Out-of-pool tenant grant at target digest -> rejected under lock with durable zero writes.
    sqlx::query(
        "DELETE FROM platform_iam.tenant_permissions WHERE tenant_id='t1' AND permission_id='1'",
    )
    .execute(&pool)
    .await
    .expect("induce out-of-pool grant");
    let before_oob = read_state_snapshot(&pool).await;
    let mut tx = pool.begin().await.expect("begin oob forward replay");
    let err = apply_controlled_transition(&mut tx, &fixtures.forward)
        .await
        .err()
        .expect("out-of-pool forward AlreadyCurrent must fail closed");
    assert!(
        err.to_string()
            .contains("tenant permission assignments differ"),
        "unexpected error: {err}"
    );
    tx.rollback().await.expect("rollback failed tx");
    assert_eq!(read_state_snapshot(&pool).await, before_oob);

    // 3. Forbidden platform_only permission in tenant pool at target digest -> rejected + zero writes.
    sqlx::query(
        "INSERT INTO platform_iam.tenant_permissions(tenant_id, permission_id)
         VALUES ('t1', '1'), ('t1', '3')",
    )
    .execute(&pool)
    .await
    .expect("induce forbidden pool entry");
    let before_forbidden = read_state_snapshot(&pool).await;
    let mut tx = pool.begin().await.expect("begin forbidden forward replay");
    let err = apply_controlled_transition(&mut tx, &fixtures.forward)
        .await
        .err()
        .expect("forbidden-pool forward AlreadyCurrent must fail closed");
    assert!(
        err.to_string()
            .contains("tenant permission assignments differ"),
        "unexpected error: {err}"
    );
    tx.rollback().await.expect("rollback failed tx");
    assert_eq!(read_state_snapshot(&pool).await, before_forbidden);

    pool.close().await;
}

#[tokio::test]
#[ignore = "requires fresh owned PG16 DB via FLARE_IAM_PG_TEST_URL"]
async fn rollback_already_current_enforces_tenant_assignments_under_lock() {
    let fixtures = build_test_transitions();
    let pool =
        connect_and_seed_minimal_iam(fixtures.rollback.target_digest(), 1_700_000_000_002).await;

    // 1. Valid tenant assignment at rollback target -> idempotent AlreadyCurrent with zero writes.
    let before_valid = read_state_snapshot(&pool).await;
    let mut tx = pool.begin().await.expect("begin valid rollback replay");
    let outcome = apply_controlled_transition(&mut tx, &fixtures.rollback)
        .await
        .expect("valid rollback AlreadyCurrent must succeed");
    assert_eq!(outcome, CatalogRotationOutcome::AlreadyCurrent);
    tx.commit().await.expect("commit no-op rollback replay");
    assert_eq!(read_state_snapshot(&pool).await, before_valid);

    // 2. Out-of-pool tenant grant at rollback target -> rejected under lock with durable zero writes.
    sqlx::query(
        "DELETE FROM platform_iam.tenant_permissions WHERE tenant_id='t1' AND permission_id='1'",
    )
    .execute(&pool)
    .await
    .expect("induce out-of-pool grant");
    let before_oob = read_state_snapshot(&pool).await;
    let mut tx = pool.begin().await.expect("begin oob rollback replay");
    let err = apply_controlled_transition(&mut tx, &fixtures.rollback)
        .await
        .err()
        .expect("out-of-pool rollback AlreadyCurrent must fail closed");
    assert!(
        err.to_string()
            .contains("tenant permission assignments differ"),
        "unexpected error: {err}"
    );
    tx.rollback().await.expect("rollback failed tx");
    assert_eq!(read_state_snapshot(&pool).await, before_oob);

    // 3. Forbidden platform_only permission in tenant pool at rollback target -> rejected + zero writes.
    sqlx::query(
        "INSERT INTO platform_iam.tenant_permissions(tenant_id, permission_id)
         VALUES ('t1', '1'), ('t1', '3')",
    )
    .execute(&pool)
    .await
    .expect("induce forbidden pool entry");
    let before_forbidden = read_state_snapshot(&pool).await;
    let mut tx = pool.begin().await.expect("begin forbidden rollback replay");
    let err = apply_controlled_transition(&mut tx, &fixtures.rollback)
        .await
        .err()
        .expect("forbidden-pool rollback AlreadyCurrent must fail closed");
    assert!(
        err.to_string()
            .contains("tenant permission assignments differ"),
        "unexpected error: {err}"
    );
    tx.rollback().await.expect("rollback failed tx");
    assert_eq!(read_state_snapshot(&pool).await, before_forbidden);

    pool.close().await;
}

#[tokio::test]
#[ignore = "requires fresh owned PG16 DB via FLARE_IAM_PG_TEST_URL"]
async fn metadata_rotation_already_current_enforces_tenant_assignments_under_lock() {
    let fixtures = build_test_transitions();
    let target_digest =
        flare_admin_iam::api::PermissionCatalog::parse(fixtures.prev_source_next_doc)
            .expect("parse metadata target")
            .digest()
            .to_owned();
    let pool = connect_and_seed_minimal_iam(&target_digest, 1_700_000_000_003).await;

    let before_valid = read_state_snapshot(&pool).await;
    let mut tx = pool.begin().await.expect("begin valid metadata replay");
    rotate_metadata(&mut tx, &fixtures.metadata_only)
        .await
        .expect("valid metadata AlreadyCurrent must succeed");
    tx.commit().await.expect("commit no-op metadata replay");
    assert_eq!(read_state_snapshot(&pool).await, before_valid);

    sqlx::query(
        "DELETE FROM platform_iam.tenant_permissions WHERE tenant_id='t1' AND permission_id='1'",
    )
    .execute(&pool)
    .await
    .expect("induce out-of-pool grant");
    let before_oob = read_state_snapshot(&pool).await;
    let mut tx = pool.begin().await.expect("begin oob metadata replay");
    let err = rotate_metadata(&mut tx, &fixtures.metadata_only)
        .await
        .err()
        .expect("out-of-pool metadata AlreadyCurrent must fail closed");
    assert!(
        err.to_string()
            .contains("tenant permission assignments differ"),
        "unexpected error: {err}"
    );
    tx.rollback().await.expect("rollback failed tx");
    assert_eq!(read_state_snapshot(&pool).await, before_oob);

    pool.close().await;
}
