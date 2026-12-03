//! Owned initial model: a tenant created inside a caller's transaction, and the host's
//! TenantHook following suspension and resumption in the same transaction.
use flare_admin_iam::api::{Actor, IamKeys, initialization};
use flare_admin_kernel::api::{Error, InTx, Result};
use flare_admin_tenancy::api::{
    CreateTenant, InitialOwner, Postgres, TENANTS_CREATE, TenantHook, TenantRepository,
    UpdateTenant, tenant_parent,
};
use serde_json::Value;
use sqlx::PgPool;
use std::sync::{Arc, Mutex};

/// Records each activity change after fencing the tenant parent, as a host's rows would; when
/// `refuse` is set it fails instead, which must roll the tenant write back.
#[derive(Default)]
struct Recorder {
    seen: Mutex<Vec<(String, bool)>>,
    refuse: bool,
}

#[async_trait::async_trait]
impl TenantHook for Recorder {
    async fn activity_changed(&self, tx: &mut InTx<'_>, tenant: &str, active: bool) -> Result<()> {
        tenant_parent::lock_existing_tenant(tx, tenant)
            .await
            .map_err(|_| Error::Unavailable)?;
        if self.refuse {
            return Err(Error::Conflict("host refused".into()));
        }
        self.seen.lock().unwrap().push((tenant.into(), active));
        Ok(())
    }
}

fn input(code: &str) -> CreateTenant {
    CreateTenant {
        code: code.into(),
        name: format!("Tenant {code}"),
        owner: InitialOwner {
            username: format!("{code}_owner"),
            display_name: "Owner".into(),
            password: "owned-initial-password".into(),
            phone: None,
            email: None,
        },
    }
}

async fn exists(pool: &PgPool, code: &str) -> bool {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_catalog.tenants WHERE code=$1)")
        .bind(code)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn active(pool: &PgPool, tenant: &str) -> bool {
    sqlx::query_scalar("SELECT is_active FROM platform_catalog.tenants WHERE id=$1")
        .bind(tenant)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires the owned local context PG fixture (make test-pg)"]
async fn tenant_provisioning_and_hook_follow_the_callers_transaction() {
    let url = std::env::var("PLATFORM_CONTEXT_TEST_DATABASE_URL").expect("owned fixture");
    let migrator = std::env::var("PLATFORM_CONTEXT_TEST_DATABASE_OWNER").expect("owner role");
    let tag = std::env::var("PLATFORM_CONTEXT_TEST_OWNER").expect("ownership tag");
    let pool = PgPool::connect(&url).await.unwrap();
    let comment: Option<String> = sqlx::query_scalar(
        "SELECT shobj_description(oid,'pg_database') FROM pg_database WHERE datname=current_database()",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        comment.as_deref() == Some(tag.as_str()) && tag.ends_with(":tn"),
        "owned tenancy fixture required"
    );
    let mut owner_url = reqwest::Url::parse(&url).unwrap();
    owner_url.set_username(&migrator).unwrap();
    let owner = PgPool::connect(owner_url.as_str()).await.unwrap();
    let host = flare_admin::bootstrap::wire::iam::host().unwrap();
    let _lease = flare_admin_iam::api::initialize(pool.clone())
        .await
        .unwrap();
    let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
    let keys = IamKeys::ed25519("iam-1", key.verifying_key().as_bytes());
    let admin = initialization::initialize(
        &pool,
        &host,
        "tenancy_admin",
        "owned-initial-password",
        &keys,
    )
    .await
    .unwrap();
    // The fixture administrator has changed the bootstrap password.
    sqlx::query("UPDATE platform_iam.flare_iam_employees SET attrs='{}'::jsonb WHERE id=$1")
        .bind(&admin.admin_id)
        .execute(&owner)
        .await
        .unwrap();
    let actor = Actor {
        id: admin.admin_id.clone(),
        name: "tenancy_admin".into(),
        tenant_id: None,
        role: "platform_admin".into(),
        must_change_password: false,
    };
    let recorder = Arc::new(Recorder::default());
    let tenants = Postgres::new(pool.clone(), keys.clone(), host.clone(), recorder.clone());

    // The caller's transaction owns the outcome: a rollback leaves nothing behind.
    let mut tx = pool.begin().await.unwrap();
    tenants
        .provision_tenant_in(
            &mut InTx::of(&mut tx),
            &actor,
            input("tn-rolled"),
            TENANTS_CREATE,
        )
        .await
        .unwrap();
    // The caller's transaction now runs under the tenancy limits.
    let (lock, statement): (String, String) = sqlx::query_as(
        "SELECT current_setting('lock_timeout'),current_setting('statement_timeout')",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!((lock.as_str(), statement.as_str()), ("2s", "5s"));
    tx.rollback().await.unwrap();
    assert!(!exists(&pool, "tn-rolled").await);
    let mut tx = pool.begin().await.unwrap();
    let created: Value = tenants
        .provision_tenant_in(
            &mut InTx::of(&mut tx),
            &actor,
            input("tn-kept"),
            TENANTS_CREATE,
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let tenant = created["tenant_id"].as_str().unwrap().to_owned();
    let owners: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM platform_iam.flare_iam_employees WHERE tenant_id=$1 AND username='tn-kept_owner'",
    )
    .bind(&tenant)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(owners, 1, "the owner is provisioned with the tenant");
    // A database error inside the provisioning savepoint (a duplicate code, 23505) rolls back
    // only the savepoint: the caller's transaction stays usable and its own write commits.
    let mut tx = pool.begin().await.unwrap();
    assert!(
        tenants
            .provision_tenant_in(
                &mut InTx::of(&mut tx),
                &actor,
                input("tn-kept"),
                TENANTS_CREATE
            )
            .await
            .is_err()
    );
    sqlx::query("INSERT INTO platform_catalog.tenants(code,name) VALUES('tn-caller','Caller')")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(exists(&pool, "tn-caller").await);
    let tenant_staff = Actor {
        tenant_id: Some(tenant.clone()),
        ..actor.clone()
    };
    let mut tx = pool.begin().await.unwrap();
    assert!(matches!(
        tenants
            .provision_tenant_in(
                &mut InTx::of(&mut tx),
                &tenant_staff,
                input("tn-denied"),
                TENANTS_CREATE
            )
            .await,
        Err(Error::Forbidden)
    ));
    tx.rollback().await.unwrap();

    // A host provisions under its own command's code: a platform staff member holding only
    // that code may, one without it, tenant staff and a code outside the catalog may not.
    sqlx::raw_sql("INSERT INTO platform_iam.flare_iam_employees(id,tenant_id,username,password_hash,attrs) VALUES('19100001',NULL,'tn-reviewer','not-a-login','{}');
        INSERT INTO platform_iam.flare_iam_roles(id,scope_type,code,name) VALUES('19100002','platform','tn-review','Reviewer');
        INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT '19100002',id FROM platform_iam.flare_iam_permissions WHERE code='catalog:tenants:read';
        INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) VALUES('19100001','19100002','platform','')")
        .execute(&owner)
        .await
        .unwrap();
    let reviewer = Actor {
        id: "19100001".into(),
        name: "tn-reviewer".into(),
        ..actor.clone()
    };
    let provision = |who: Actor, code: &'static str, by: &'static str| {
        let (pool, tenants) = (pool.clone(), &tenants);
        async move {
            let mut tx = pool.begin().await.unwrap();
            let result = tenants
                .provision_tenant_in(&mut InTx::of(&mut tx), &who, input(code), by)
                .await;
            tx.rollback().await.unwrap();
            result
        }
    };
    assert!(
        provision(reviewer.clone(), "tn-reviewed", "catalog:tenants:read")
            .await
            .is_ok(),
        "the named code alone authorizes provisioning"
    );
    assert!(matches!(
        provision(reviewer.clone(), "tn-unnamed", TENANTS_CREATE).await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        provision(
            Actor {
                tenant_id: Some(tenant.clone()),
                ..reviewer.clone()
            },
            "tn-staff",
            "catalog:tenants:read"
        )
        .await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        provision(actor.clone(), "tn-unknown", "im:applications:review").await,
        Err(Error::Validation(_))
    ));
    assert!(!exists(&pool, "tn-reviewed").await);

    // The hook follows suspension and resumption, never a rename.
    let patch = |name: Option<&str>, is_active: Option<bool>, revision: i64| UpdateTenant {
        name: name.map(str::to_owned),
        is_active,
        revision: i32::try_from(revision).unwrap(),
    };
    let revision = |value: &Value| value["revision"].as_i64().unwrap();
    let renamed = tenants
        .update_tenant(
            &actor,
            &tenant,
            patch(Some("Renamed"), None, revision(&created)),
        )
        .await
        .unwrap();
    let suspended = tenants
        .update_tenant(
            &actor,
            &tenant,
            patch(None, Some(false), revision(&renamed)),
        )
        .await
        .unwrap();
    let resumed = tenants
        .update_tenant(
            &actor,
            &tenant,
            patch(None, Some(true), revision(&suspended)),
        )
        .await
        .unwrap();
    assert_eq!(
        *recorder.seen.lock().unwrap(),
        [(tenant.clone(), false), (tenant.clone(), true)]
    );

    // A refusing hook rolls the whole suspension back.
    let refusing = Postgres::new(
        pool.clone(),
        keys,
        host,
        Arc::new(Recorder {
            refuse: true,
            ..Default::default()
        }),
    );
    assert!(matches!(
        refusing
            .update_tenant(
                &actor,
                &tenant,
                patch(None, Some(false), revision(&resumed))
            )
            .await,
        Err(Error::Conflict(_))
    ));
    assert!(
        active(&pool, &tenant).await,
        "the refused suspension rolled back"
    );
    owner.close().await;
    pool.close().await;
}
