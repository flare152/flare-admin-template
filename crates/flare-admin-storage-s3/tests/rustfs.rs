use std::{env, time::Duration};

use flare_admin_storage_s3::api::{
    ByteStream, Credentials, Error, ObjectKey, ObjectRange, PresignedRequest, S3Store, Settings,
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

fn required(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} is required to run the RustFS contract"))
}

async fn send(request: PresignedRequest, body: Option<Vec<u8>>) -> reqwest::Response {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("build HTTP client");
    let mut result = client.request(
        request.method().parse().expect("signed HTTP method"),
        request.uri(),
    );
    for (key, value) in request.headers() {
        result = result.header(key, value);
    }
    if let Some(body) = body {
        result = result.body(body);
    }
    result
        .send()
        .await
        .unwrap_or_else(|_| panic!("presigned HTTP request failed"))
}

#[tokio::test]
#[ignore = "requires a real RustFS instance and dedicated writable test bucket"]
async fn rustfs_object_contract() {
    let bucket = required("FLARE_TEST_RUSTFS_BUCKET");
    let endpoint = required("FLARE_TEST_RUSTFS_ENDPOINT");
    let credentials = Credentials::new(
        required("FLARE_TEST_RUSTFS_ACCESS_KEY"),
        required("FLARE_TEST_RUSTFS_SECRET_KEY"),
        None,
        None,
        "rustfs-contract",
    );
    if env::var("FLARE_TEST_RUSTFS_CREATE_BUCKET").as_deref() == Ok("1") {
        use aws_sdk_s3::{
            Client,
            config::{Builder, Region},
            types::{BucketVersioningStatus, VersioningConfiguration},
        };

        let client = Client::from_conf(
            Builder::new()
                .behavior_version_latest()
                .region(Region::new("us-east-1"))
                .credentials_provider(credentials.clone())
                .endpoint_url(&endpoint)
                .force_path_style(true)
                .build(),
        );
        client
            .create_bucket()
            .bucket(&bucket)
            .send()
            .await
            .unwrap_or_else(|_| panic!("create the dedicated RustFS test bucket"));
        client
            .put_bucket_versioning()
            .bucket(&bucket)
            .versioning_configuration(
                VersioningConfiguration::builder()
                    .status(BucketVersioningStatus::Enabled)
                    .build(),
            )
            .send()
            .await
            .unwrap_or_else(|_| panic!("enable dedicated test-bucket versioning"));
    }
    let store = S3Store::new(
        Settings {
            bucket,
            region: "us-east-1".into(),
            endpoint: Some(endpoint),
            public_endpoint: None,
            path_style: true,
            timeout: Duration::from_secs(15),
        },
        credentials,
    )
    .expect("build RustFS client");
    store
        .require_versioning()
        .await
        .expect("bucket versioning is enabled");
    let run = Uuid::new_v4();
    let key = ObjectKey::new(format!("tests/{run}/conditional")).unwrap();
    let signed_key = ObjectKey::new(format!("tests/{run}/presigned")).unwrap();
    let wrong_digest = ObjectKey::new(format!("tests/{run}/wrong-digest")).unwrap();
    let body = b"s3 contract fixture";
    let size = body.len() as u64;
    let hash: [u8; 32] = Sha256::digest(body).into();

    let uploaded = store
        .put_if_absent(&key, size, &hash, ByteStream::from_static(body))
        .await
        .expect("conditional upload");
    let stat = store
        .head(&key, uploaded.version.as_ref())
        .await
        .expect("object HEAD");
    assert_eq!(stat.size, size);
    assert_eq!(stat.version, uploaded.version);
    assert_eq!(stat.checksum_sha256, uploaded.checksum_sha256);
    assert_eq!(
        store
            .put_if_absent(&key, size, &hash, ByteStream::from_static(body))
            .await,
        Err(Error::AlreadyExists),
        "existing keys must not be overwritten"
    );
    assert_eq!(
        store
            .put_if_absent(&wrong_digest, size, &[0; 32], ByteStream::from_static(body))
            .await,
        Err(Error::Integrity),
        "content mismatch must be rejected by the object server"
    );
    assert_eq!(store.head(&wrong_digest, None).await, Err(Error::NotFound));

    let mut bytes = Vec::new();
    store
        .get(&key, uploaded.version.as_ref(), None, size)
        .await
        .unwrap()
        .write_to(&mut bytes)
        .await
        .unwrap();
    assert_eq!(bytes, body);
    let mut bytes = Vec::new();
    store
        .get(
            &key,
            uploaded.version.as_ref(),
            Some(ObjectRange::inclusive(3, 9).unwrap()),
            7,
        )
        .await
        .unwrap()
        .write_to(&mut bytes)
        .await
        .unwrap();
    assert_eq!(bytes, &body[3..=9]);
    assert!(matches!(
        store
            .get(&key, uploaded.version.as_ref(), None, size - 1)
            .await,
        Err(Error::Length)
    ));

    let ttl = Duration::from_secs(60);
    let request = store
        .presign_put_if_absent(&signed_key, size, &hash, ttl)
        .await
        .expect("sign PUT");
    let header_names = request
        .headers()
        .map(|(name, _)| name.to_owned())
        .collect::<Vec<_>>();
    let response = send(request, Some(body.to_vec())).await;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        let code = body
            .split_once("<Code>")
            .and_then(|(_, tail)| tail.split_once("</Code>"))
            .map(|(code, _)| code)
            .filter(|code| code.bytes().all(|b| b.is_ascii_alphanumeric()));
        panic!("presigned PUT returned {status} {code:?}; request header names {header_names:?}");
    }
    let signed_stat = store
        .head(&signed_key, None)
        .await
        .expect("stored presigned object");
    let request = store
        .presign_get(&signed_key, signed_stat.version.as_ref(), ttl)
        .await
        .expect("sign GET");
    let download = send(request, None).await;
    assert!(download.status().is_success());
    assert_eq!(
        download
            .bytes()
            .await
            .unwrap_or_else(|_| panic!("read signed object"))
            .as_ref(),
        body
    );

    store
        .delete(&key, uploaded.version.as_ref())
        .await
        .expect("delete exact version");
    store
        .delete(&signed_key, signed_stat.version.as_ref())
        .await
        .expect("delete signed object");
    assert_eq!(store.head(&key, None).await, Err(Error::NotFound));
    assert_eq!(store.head(&signed_key, None).await, Err(Error::NotFound));
}
