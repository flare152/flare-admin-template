//! Opt-in CRUD evidence against the disposable context database that scripts/test-pg.py
//! initializes (`make test-pg`); never point it at a shared cluster.
use flare_admin_asset::api::{CommandHandler, Input, Postgres, QueryHandler};
use flare_admin_kernel::{Error, Page, TenantId};
use sqlx::postgres::PgPoolOptions;

fn input(code: &str) -> Input {
    Input {
        code: code.into(),
        name: code.into(),
        location: String::new(),
        custodian: String::new(),
        description: String::new(),
        quantity: 0,
        is_active: false,
    }
}
#[tokio::test(flavor = "current_thread")]
#[ignore = "requires the disposable context database from scripts/test-pg.py"]
async fn crud_is_tenant_scoped_and_revisioned() {
    let url = std::env::var("PLATFORM_CONTEXT_TEST_DATABASE_URL")
        .expect("PLATFORM_CONTEXT_TEST_DATABASE_URL");
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(&url)
        .await
        .expect("connect");
    let commands = CommandHandler(Postgres { pool: pool.clone() });
    let queries = QueryHandler(Postgres { pool });
    let (own, other) = (
        TenantId::new("9101").unwrap(),
        TenantId::new("9102").unwrap(),
    );
    let id = commands.create(&own, input("first")).await.expect("create");
    let page = queries.list(&own, Page::default()).await.expect("list");
    assert_eq!(
        (
            page.total,
            page.items[0].id.as_str(),
            page.items[0].revision
        ),
        (1, id.as_str(), 1)
    );
    assert_eq!(
        queries
            .list(&other, Page::default())
            .await
            .expect("list other")
            .total,
        0
    );
    assert!(matches!(
        queries.detail(&other, &id).await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        commands.update(&other, &id, 1, input("other")).await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        commands.delete(&other, &id, 1).await,
        Err(Error::NotFound)
    ));
    commands
        .update(&own, &id, 1, input("second"))
        .await
        .expect("update");
    let record = queries.detail(&own, &id).await.expect("detail");
    assert_eq!((record.code.as_str(), record.revision), ("second", 2));
    assert!(matches!(
        commands.update(&own, &id, 1, input("stale")).await,
        Err(Error::Conflict(_))
    ));
    assert!(matches!(
        commands.delete(&own, &id, 1).await,
        Err(Error::Conflict(_))
    ));
    commands.delete(&own, &id, 2).await.expect("delete");
    assert_eq!(
        queries
            .list(&own, Page::default())
            .await
            .expect("list after delete")
            .total,
        0
    );
}
