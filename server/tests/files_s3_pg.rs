#![cfg(feature = "files-s3")]

use std::{env, time::Duration};

use flare_admin::bootstrap::{
    initial::{
        db_roles::{LoginRole, Logins, render},
        schema::{initialize_with_files, validate, validate_with_files},
    },
    wire::{files::Backend, iam},
};
use flare_admin_files::api::{
    BytesStore, Cleanup, CommandHandler, Postgres, QueryHandler, UploadFile,
};
use flare_admin_kernel::api::{
    Error, TenantId,
    scheduler::{
        application::TaskHandler,
        domain::{Claim, JobOwner},
    },
};
use flare_admin_storage_s3::api::{Credentials, ObjectKey, ObjectVersion, S3Store, Settings};
use serde_json::json;
use sqlx::{PgPool, postgres::PgConnectOptions};

fn required(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} is required for the Files S3 contract"))
}

async fn pool(socket: &str, login: &str, database: &str) -> PgPool {
    PgPool::connect_with(
        PgConnectOptions::new()
            .socket(socket)
            .username(login)
            .database(database),
    )
    .await
    .unwrap_or_else(|_| panic!("connect to isolated Files fixture as {login}"))
}

#[tokio::test]
#[ignore = "requires the private PostgreSQL cluster and versioned RustFS bucket from scripts/test-rustfs.sh"]
async fn files_s3_round_trip_with_real_roles_and_cleanup() {
    let socket = required("FLARE_TEST_FILES_PG_SOCKET");
    let expected_socket = std::path::Path::new(&socket);
    assert!(expected_socket.is_absolute());
    assert!(
        expected_socket
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("flare-admin-files-pg."))
    );
    let admin = pool(&socket, "postgres", "postgres").await;
    let used_socket: String =
        sqlx::query_scalar("SELECT current_setting('unix_socket_directories')")
            .fetch_one(&admin)
            .await
            .unwrap();
    assert_eq!(
        std::fs::canonicalize(used_socket).unwrap(),
        std::fs::canonicalize(&socket).unwrap()
    );

    let roles = [
        "files_test_api",
        "files_test_worker",
        "files_test_reader",
        "files_test_migrate",
    ];
    for name in roles {
        sqlx::raw_sql(&format!("CREATE ROLE {name} LOGIN"))
            .execute(&admin)
            .await
            .unwrap();
    }
    let logins = Logins {
        api: Some(LoginRole::parse("api", roles[0]).unwrap()),
        worker: Some(LoginRole::parse("worker", roles[1]).unwrap()),
        reader: Some(LoginRole::parse("reader", roles[2]).unwrap()),
        migrator: Some(LoginRole::parse("migrator", roles[3]).unwrap()),
    };
    sqlx::raw_sql(&render(&logins))
        .execute(&admin)
        .await
        .unwrap();
    sqlx::raw_sql("CREATE DATABASE files_s3_fixture OWNER files_test_migrate")
        .execute(&admin)
        .await
        .unwrap();

    let database = "files_s3_fixture";
    let migrate = pool(&socket, roles[3], database).await;
    let host = iam::host().unwrap();
    assert!(
        initialize_with_files(migrate.acquire().await.unwrap(), &host.catalog, Backend::S3)
            .await
            .unwrap()
    );
    assert!(
        !initialize_with_files(migrate.acquire().await.unwrap(), &host.catalog, Backend::S3)
            .await
            .unwrap()
    );
    let api = pool(&socket, roles[0], database).await;
    let worker = pool(&socket, roles[1], database).await;
    let reader = pool(&socket, roles[2], database).await;
    validate_with_files(&api, &host.catalog, Backend::S3)
        .await
        .unwrap();
    assert!(
        validate(&api, &host.catalog).await.is_err(),
        "switching backends must refuse the initialized model"
    );

    let store = S3Store::new(
        Settings {
            bucket: required("FLARE_TEST_RUSTFS_BUCKET"),
            region: "us-east-1".into(),
            endpoint: Some(required("FLARE_TEST_RUSTFS_ENDPOINT")),
            public_endpoint: None,
            path_style: true,
            timeout: Duration::from_secs(15),
        },
        Credentials::new(
            required("FLARE_TEST_RUSTFS_ACCESS_KEY"),
            required("FLARE_TEST_RUSTFS_SECRET_KEY"),
            None,
            None,
            "files-contract",
        ),
    )
    .unwrap();
    let backend = BytesStore::S3(store.clone());
    let commands = CommandHandler(Postgres::new(api.clone(), backend.clone()));
    let queries = QueryHandler(Postgres::new(reader.clone(), backend));
    let tenant = TenantId::new("123").unwrap();
    let other = TenantId::new("456").unwrap();
    let body = b"stored by the tenant command";
    let id = commands
        .upload(UploadFile {
            tenant: tenant.clone(),
            actor: "1000".into(),
            name: "report.txt".into(),
            bytes: body.to_vec(),
        })
        .await
        .unwrap();

    assert_eq!(queries.download(&tenant, &id).await.unwrap().bytes, body);
    assert!(matches!(
        queries.download(&other, &id).await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        commands.delete(&other, &id).await,
        Err(Error::NotFound)
    ));
    let postgres_blobs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM platform_files.flare_file_contents")
            .fetch_one(&reader)
            .await
            .unwrap();
    assert_eq!(
        postgres_blobs, 0,
        "the S3 backend stores no PostgreSQL bytes"
    );
    assert!(
        sqlx::query("UPDATE platform_files.s3_objects SET file_id=NULL")
            .execute(&reader)
            .await
            .is_err(),
        "reader cannot detach an object"
    );
    assert!(
        sqlx::query("DELETE FROM platform_files.s3_objects")
            .execute(&api)
            .await
            .is_err(),
        "only the worker may retire object reservations"
    );

    let result = commands
        .upload(UploadFile {
            tenant: tenant.clone(),
            actor: "cannot-fit-in-the-created-by-column".into(),
            name: "interrupted.txt".into(),
            bytes: b"stored before the database failure".to_vec(),
        })
        .await;
    assert!(result.is_err());
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM platform_files.flare_files")
        .fetch_one(&reader)
        .await
        .unwrap();
    assert_eq!(count, 1, "failed metadata remains invisible");
    let (orphan_key,): (String,) =
        sqlx::query_as("SELECT object_key FROM platform_files.s3_objects WHERE file_id IS NULL")
            .fetch_one(&reader)
            .await
            .unwrap();
    let orphan_key = ObjectKey::new(orphan_key).unwrap();
    assert!(
        store
            .head(&orphan_key, None)
            .await
            .unwrap()
            .version
            .is_some()
    );

    let (key, version): (String, String) = sqlx::query_as(
        "SELECT object_key,object_version FROM platform_files.s3_objects WHERE file_id=$1",
    )
    .bind(&id)
    .fetch_one(&reader)
    .await
    .unwrap();
    let key = ObjectKey::new(key).unwrap();
    let version = ObjectVersion::new(version).unwrap();
    commands.delete(&tenant, &id).await.unwrap();
    assert!(matches!(
        queries.download(&tenant, &id).await,
        Err(Error::NotFound)
    ));
    assert!(store.head(&key, Some(&version)).await.is_ok());

    sqlx::query("UPDATE platform_files.s3_objects SET cleanup_after_ms=0 WHERE file_id IS NULL")
        .execute(&worker)
        .await
        .unwrap();
    let task = Cleanup {
        pool: worker,
        store: store.clone(),
    };
    let claim = Claim {
        job_id: "files-cleanup".into(),
        owner: JobOwner::Platform,
        handler: task.code().into(),
        params: json!({}),
        run_id: "files-cleanup-test".into(),
    };
    assert_eq!(task.execute(&claim).await.unwrap(), json!({ "cleaned": 2 }));
    assert_eq!(task.execute(&claim).await.unwrap(), json!({ "cleaned": 0 }));
    assert_eq!(
        store.head(&orphan_key, None).await,
        Err(flare_admin_storage_s3::api::Error::NotFound)
    );
    assert_eq!(
        store.head(&key, Some(&version)).await,
        Err(flare_admin_storage_s3::api::Error::NotFound)
    );
}
