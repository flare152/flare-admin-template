//! Target bootstrap business checks; fixture DDL only, never initialize user DBs.
use flare_admin_iam::api::{IamKeys, initialization};
use sqlx::PgPool;
pub async fn run(pool: &PgPool) -> anyhow::Result<()> {
    super::initial_schema_fixture::create(pool).await?;
    let _id_lease = flare_admin_iam::api::initialize(pool.clone()).await?;
    let retired: bool = sqlx::query_scalar("SELECT to_regclass('platform_iam.flare_iam_user_roles') IS NULL AND to_regclass('platform_iam.tenant_superusers') IS NULL")
        .fetch_one(pool).await?;
    assert!(retired, "bootstrap fixture must use the current model");
    assert!(initialization::require_initialized(pool).await.is_err());
    let key = ed25519_dalek::SigningKey::from_bytes(&[42; 32]);
    let keys = IamKeys::ed25519("iam-1", key.verifying_key().as_bytes());
    let outbox = flare_admin_iam::api::RoleChangeOutbox;
    assert!(
        initialization::initialize(
            pool,
            "bootstrap_owner",
            "owned-bootstrap-password",
            &IamKeys::none(),
            &outbox
        )
        .await
        .is_err()
    );
    sqlx::raw_sql("CREATE FUNCTION platform_catalog.bootstrap_tail_fail() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.kind='role_bundle' THEN RAISE EXCEPTION 'owned initial outbox failure'; END IF; RETURN NEW; END $$; CREATE TRIGGER bootstrap_tail_fail BEFORE INSERT ON platform_catalog.flare_control_outbox FOR EACH ROW EXECUTE FUNCTION platform_catalog.bootstrap_tail_fail();").execute(pool).await?;
    assert!(
        initialization::initialize(
            pool,
            "bootstrap_owner",
            "owned-bootstrap-password",
            &keys,
            &outbox
        )
        .await
        .is_err()
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM platform_iam.flare_iam_employees")
        .fetch_one(pool)
        .await?;
    assert_eq!(count, 0);
    sqlx::raw_sql("DROP TRIGGER bootstrap_tail_fail ON platform_catalog.flare_control_outbox; DROP FUNCTION platform_catalog.bootstrap_tail_fail();").execute(pool).await?;
    let (a, b) = tokio::join!(
        initialization::initialize(
            pool,
            "bootstrap_owner",
            "owned-bootstrap-password",
            &keys,
            &outbox
        ),
        initialization::initialize(
            pool,
            "bootstrap_owner",
            "owned-bootstrap-password",
            &keys,
            &outbox
        )
    );
    let (a, b) = (a?, b?);
    assert_ne!(a.created, b.created);
    assert_eq!(a.admin_id, b.admin_id);
    let bound:i64=sqlx::query_scalar("SELECT count(*) FROM platform_iam.role_bindings WHERE subject_id=$1 AND scope_type='platform'").bind(&a.admin_id).fetch_one(pool).await?;
    assert_eq!(bound, 1);
    let existing = initialization::require_initialized(pool).await?;
    assert_eq!(existing.admin_id, a.admin_id);
    assert!(existing.must_change_password);
    let hash: String = sqlx::query_scalar(
        "SELECT password_hash FROM platform_iam.flare_iam_employees WHERE id=$1",
    )
    .bind(&a.admin_id)
    .fetch_one(pool)
    .await?;
    let replay = initialization::initialize(
        pool,
        "bootstrap_owner",
        "different-password-intent",
        &keys,
        &outbox,
    )
    .await?;
    assert!(!replay.created);
    let after: String = sqlx::query_scalar(
        "SELECT password_hash FROM platform_iam.flare_iam_employees WHERE id=$1",
    )
    .bind(&a.admin_id)
    .fetch_one(pool)
    .await?;
    assert_eq!(hash, after);
    let intents: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM platform_catalog.flare_control_outbox WHERE kind='role_bundle'",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(intents, 1);
    let keys =
        flare_admin::interface::http::iam::session::StaffKeys::from_signing_key("iam-1", &key)?;
    let sessions = flare_admin_iam::api::BoundStaffSessions::new(
        pool.clone(),
        keys.signer,
        keys.projection_keys,
        std::sync::Arc::new(outbox),
    );
    let session = sessions
        .login(
            &a.admin_id,
            None,
            "owned-bootstrap-password",
            "owned-bootstrap-session",
        )
        .await?;
    assert!(session.identity.must_change_password);
    use flare_admin_iam::api::IdentityReadModel;
    let identity = flare_admin_iam::api::Postgres { pool: pool.clone() };
    let actor = identity
        .authority(&a.admin_id, None)
        .await?
        .actor(&a.admin_id);
    let profile = identity.profile(&actor).await?;
    assert_eq!(profile["username"], "bootstrap_owner");
    assert_eq!(profile["must_change_password"], true);
    for secret in ["password", "password_hash", "attrs"] {
        assert!(profile.get(secret).is_none());
    }
    // Selected tenant is not the platform employee's home realm. Only a real,
    // live tenant binding permits this profile context; no username exception.
    sqlx::query("INSERT INTO platform_catalog.tenants(id,code,name) VALUES('9911','profile-scope','Profile scope')")
        .execute(pool).await?;
    let tenant_role: String = sqlx::query_scalar("INSERT INTO platform_iam.flare_iam_roles(tenant_id,scope_type,code,name) VALUES('9911','tenant','profile-reader','Profile reader') RETURNING id")
        .fetch_one(pool).await?;
    sqlx::query("INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) VALUES($1,$2,'tenant','9911')")
        .bind(&a.admin_id).bind(&tenant_role).execute(pool).await?;
    let scoped = identity
        .authority(&a.admin_id, Some("9911"))
        .await?
        .actor(&a.admin_id);
    assert_eq!(
        identity.profile(&scoped).await?["username"],
        "bootstrap_owner"
    );
    sqlx::query("DELETE FROM platform_iam.role_bindings WHERE subject_id=$1 AND role_id=$2")
        .bind(&a.admin_id)
        .bind(&tenant_role)
        .execute(pool)
        .await?;
    assert!(matches!(
        identity.profile(&scoped).await,
        Err(flare_admin_kernel::api::Error::Unauthorized)
    ));
    let mut foreign = actor.clone();
    foreign.tenant_id = Some("999999".into());
    assert!(matches!(
        identity.profile(&foreign).await,
        Err(flare_admin_kernel::api::Error::Unauthorized)
    ));
    sqlx::query("UPDATE platform_iam.flare_iam_employees SET is_active=false WHERE id=$1")
        .bind(&a.admin_id)
        .execute(pool)
        .await?;
    assert!(matches!(
        identity.profile(&actor).await,
        Err(flare_admin_kernel::api::Error::Unauthorized)
    ));
    sqlx::query("UPDATE platform_iam.flare_iam_employees SET is_active=true WHERE id=$1")
        .bind(&a.admin_id)
        .execute(pool)
        .await?;
    assert!(
        initialization::initialize(
            pool,
            "different_owner",
            "owned-bootstrap-password",
            &keys_from_fixture(),
            &flare_admin_iam::api::RoleChangeOutbox
        )
        .await
        .is_err()
    );
    Ok(())
}
fn keys_from_fixture() -> IamKeys {
    IamKeys::ed25519(
        "iam-1",
        ed25519_dalek::SigningKey::from_bytes(&[42; 32])
            .verifying_key()
            .as_bytes(),
    )
}
