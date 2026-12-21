//! Opt-in integration test on a disposable PostgreSQL cluster. Provision the
//! standard kernel owner and API/worker/reader roles before running it.
use flare_admin_kernel::api::{SCHEMA, persistence::initial_schema};
use sqlx::{PgPool, postgres::PgConnection};

const OLD: &str = "a9669ffa5e3fa8806cd7f4306f932a2a64e31d9629ea5d35a894308f13f2b80e";
const NEW: &str = "631f736398575143730e5e21bbc244630607c24ed76070b68c04fa4b4cedac37";

async fn current(conn: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    initial_schema::digest(conn).await
}

#[sqlx::test(migrations = false)]
#[ignore = "requires disposable PostgreSQL with platform roles"]
async fn guarded_transition(pool: PgPool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(SCHEMA).execute(&pool).await?;
    let mut tx = pool.begin().await?;
    assert!(matches!(
        initial_schema::advance_b05(&mut tx).await,
        Err(sqlx::Error::RowNotFound)
    ));
    initial_schema::record(&mut tx, &"0".repeat(64)).await?;
    assert!(matches!(
        initial_schema::advance_b05(&mut tx).await,
        Err(sqlx::Error::RowNotFound)
    ));
    assert_eq!(current(&mut tx).await?, Some("0".repeat(64)));
    tx.rollback().await?;

    let mut conn = pool.acquire().await?;
    initial_schema::record(&mut conn, OLD).await?;
    for role in ["platform_api", "platform_worker", "platform_reader"] {
        let mut tx = pool.begin().await?;
        sqlx::query(&format!("SET LOCAL ROLE {role}"))
            .execute(&mut *tx)
            .await?;
        assert_eq!(current(&mut tx).await?.as_deref(), Some(OLD));
        let Err(sqlx::Error::Database(error)) = initial_schema::advance_b05(&mut tx).await else {
            panic!("runtime role must receive a database denial");
        };
        assert_eq!(error.code().as_deref(), Some("42501"));
        tx.rollback().await?;
    }

    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL ROLE platform_kernel_owner")
        .execute(&mut *tx)
        .await?;
    initial_schema::advance_b05(&mut tx).await?;
    assert_eq!(current(&mut tx).await?.as_deref(), Some(NEW));
    tx.rollback().await?;
    assert_eq!(current(&mut conn).await?.as_deref(), Some(OLD));

    // The initializer can hold the same lock without touching the ledger.
    let mut winner = pool.begin().await?;
    initial_schema::lock(&mut winner).await?;
    let mut contender = pool.begin().await?;
    sqlx::query("SET LOCAL lock_timeout = '100ms'")
        .execute(&mut *contender)
        .await?;
    let Err(sqlx::Error::Database(error)) = initial_schema::advance_b05(&mut contender).await
    else {
        panic!("contender must time out on the initializer lock");
    };
    assert_eq!(error.code().as_deref(), Some("55P03"));
    contender.rollback().await?;
    initial_schema::advance_b05(&mut winner).await?;
    winner.commit().await?;

    let mut replay = pool.begin().await?;
    assert!(matches!(
        initial_schema::advance_b05(&mut replay).await,
        Err(sqlx::Error::RowNotFound)
    ));
    assert_eq!(current(&mut replay).await?.as_deref(), Some(NEW));
    replay.rollback().await
}
