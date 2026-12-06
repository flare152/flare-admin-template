use std::{net::IpAddr, time::Duration};

use aws_sdk_s3::{
    Client,
    config::{
        Builder, ProvideCredentials, Region, RequestChecksumCalculation,
        ResponseChecksumValidation, SharedCredentialsProvider, retry::RetryConfig,
        timeout::TimeoutConfig,
    },
    presigning::{PresignedRequest, PresigningConfig},
    primitives::ByteStream,
    types::{BucketVersioningStatus, ChecksumMode},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use tokio::io::{AsyncReadExt, AsyncWrite};

use crate::error::Error;

pub struct Settings {
    pub bucket: String,
    pub region: String,
    pub endpoint: Option<String>,
    pub public_endpoint: Option<String>,
    pub path_style: bool,
    pub timeout: Duration,
}

fn endpoint(raw: Option<&str>) -> Result<Option<String>, Error> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let url = url::Url::parse(raw).map_err(|_| Error::Configuration)?;
    let local = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain("localhost")) => true,
        _ => false,
    };
    if url.host().is_none()
        || (url.scheme() != "https" && !(url.scheme() == "http" && local))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err(Error::Configuration);
    }
    Ok(Some(url.into()))
}

fn validate(settings: &Settings) -> Result<(), Error> {
    let bucket = &settings.bucket;
    if !(3..=63).contains(&bucket.len())
        || bucket.parse::<IpAddr>().is_ok()
        || !bucket.split('.').all(|segment| {
            !segment.is_empty()
                && !segment.starts_with('-')
                && !segment.ends_with('-')
                && segment
                    .bytes()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'-')
        })
        || settings.region.is_empty()
        || !settings
            .region
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == b'-')
        || settings.timeout.is_zero()
        || settings.timeout > Duration::from_secs(900)
    {
        return Err(Error::Configuration);
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObjectKey(String);

impl ObjectKey {
    pub fn new(key: impl Into<String>) -> Result<Self, Error> {
        let key = key.into();
        if key.len() > 1024
            || !key.split('/').all(|part| {
                !matches!(part, "" | "." | "..")
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            })
        {
            return Err(Error::ObjectReference);
        }
        Ok(Self(key))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Version IDs returned by S3 are opaque. The literal `null` is a valid version ID.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObjectVersion(String);

impl ObjectVersion {
    pub fn new(version: impl Into<String>) -> Result<Self, Error> {
        let version = version.into();
        if version.is_empty() || version.len() > 1024 || version.chars().any(char::is_control) {
            return Err(Error::ObjectReference);
        }
        Ok(Self(version))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy)]
pub struct ObjectRange {
    start: u64,
    end: u64,
}

impl ObjectRange {
    pub fn inclusive(start: u64, end: u64) -> Result<Self, Error> {
        if start > end || end >= i64::MAX as u64 {
            return Err(Error::Length);
        }
        Ok(Self { start, end })
    }

    fn header(self) -> String {
        format!("bytes={}-{}", self.start, self.end)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObjectMetadata {
    pub size: u64,
    pub version: Option<ObjectVersion>,
    pub etag: Option<String>,
    /// S3's checksum response. Full-object SHA-256 and composite checksums are distinct.
    pub checksum_sha256: Option<String>,
}

impl ObjectMetadata {
    fn new(
        size: Option<i64>,
        version: Option<&str>,
        etag: Option<&str>,
        checksum_sha256: Option<&str>,
    ) -> Result<Self, Error> {
        Ok(Self {
            size: size
                .and_then(|n| u64::try_from(n).ok())
                .ok_or(Error::Length)?,
            version: version.map(ObjectVersion::new).transpose()?,
            etag: etag.map(str::to_owned),
            checksum_sha256: checksum_sha256.map(str::to_owned),
        })
    }
}

pub struct Download {
    pub metadata: ObjectMetadata,
    body: ByteStream,
    timeout: Duration,
}

impl Download {
    /// A caller may expose the destination once the complete bounded transfer succeeds.
    pub async fn write_to<W: AsyncWrite + Unpin>(self, destination: &mut W) -> Result<u64, Error> {
        let size = self.metadata.size;
        let transfer = async {
            let mut body = self.body.into_async_read();
            let copied = tokio::io::copy(&mut (&mut body).take(size), destination)
                .await
                .map_err(|_| Error::Unavailable)?;
            if copied != size || body.read(&mut [0]).await.map_err(|_| Error::Unavailable)? != 0 {
                return Err(Error::Integrity);
            }
            Ok(copied)
        };
        tokio::time::timeout(self.timeout, transfer)
            .await
            .map_err(|_| Error::Unavailable)?
    }
}

#[derive(Clone)]
pub struct S3Store {
    client: Client,
    signer: Client,
    bucket: String,
    timeout: Duration,
}

impl S3Store {
    /// The host provisions the bucket and supplies its credential provider.
    pub fn new(
        settings: Settings,
        credentials: impl ProvideCredentials + 'static,
    ) -> Result<Self, Error> {
        validate(&settings)?;
        let service_endpoint = endpoint(settings.endpoint.as_deref())?;
        let public_endpoint = endpoint(settings.public_endpoint.as_deref())?;
        let credentials = SharedCredentialsProvider::new(credentials);
        let build = |endpoint| {
            let mut config = Builder::new()
                .behavior_version_latest()
                .region(Region::new(settings.region.clone()))
                .credentials_provider(credentials.clone())
                .force_path_style(settings.path_style)
                .timeout_config(
                    TimeoutConfig::builder()
                        .operation_timeout(settings.timeout)
                        .operation_attempt_timeout(settings.timeout)
                        .build(),
                )
                .retry_config(RetryConfig::standard().with_max_attempts(3))
                .request_checksum_calculation(RequestChecksumCalculation::WhenRequired)
                .response_checksum_validation(ResponseChecksumValidation::WhenRequired);
            config.set_endpoint_url(endpoint);
            Client::from_conf(config.build())
        };
        let client = build(service_endpoint);
        let signer = public_endpoint.map_or_else(|| client.clone(), |url| build(Some(url)));
        Ok(Self {
            client,
            signer,
            bucket: settings.bucket,
            timeout: settings.timeout,
        })
    }

    pub async fn require_versioning(&self) -> Result<(), Error> {
        let response = self
            .client
            .get_bucket_versioning()
            .bucket(&self.bucket)
            .send()
            .await
            .map_err(storage_error)?;
        if response.status() != Some(&BucketVersioningStatus::Enabled) {
            return Err(Error::Configuration);
        }
        Ok(())
    }

    /// Conditionally create an object whose full SHA-256 and byte length are known.
    pub async fn put_if_absent(
        &self,
        key: &ObjectKey,
        size: u64,
        sha256: &[u8; 32],
        body: ByteStream,
    ) -> Result<ObjectMetadata, Error> {
        let length = i64::try_from(size).map_err(|_| Error::Length)?;
        let checksum = STANDARD.encode(sha256);
        let response = self
            .client
            .put_object()
            .bucket(&self.bucket)
            .key(key.as_str())
            .if_none_match("*")
            .content_length(length)
            .checksum_sha256(&checksum)
            .body(body)
            .send()
            .await
            .map_err(storage_error)?;
        if response
            .checksum_sha256()
            .is_some_and(|actual| actual != checksum)
        {
            return Err(Error::Integrity);
        }
        ObjectMetadata::new(
            Some(length),
            response.version_id(),
            response.e_tag(),
            Some(&checksum),
        )
    }

    pub async fn head(
        &self,
        key: &ObjectKey,
        version: Option<&ObjectVersion>,
    ) -> Result<ObjectMetadata, Error> {
        let response = self
            .client
            .head_object()
            .bucket(&self.bucket)
            .key(key.as_str())
            .set_version_id(version.map(|id| id.as_str().to_owned()))
            .checksum_mode(ChecksumMode::Enabled)
            .send()
            .await
            .map_err(storage_error)?;
        ObjectMetadata::new(
            response.content_length(),
            response.version_id(),
            response.e_tag(),
            response.checksum_sha256(),
        )
    }

    pub async fn get(
        &self,
        key: &ObjectKey,
        version: Option<&ObjectVersion>,
        range: Option<ObjectRange>,
        max_bytes: u64,
    ) -> Result<Download, Error> {
        if range.is_some_and(|r| r.end - r.start + 1 > max_bytes) {
            return Err(Error::Length);
        }
        let response = self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(key.as_str())
            .set_version_id(version.map(|id| id.as_str().to_owned()))
            .set_range(range.map(ObjectRange::header))
            .set_checksum_mode(range.is_none().then_some(ChecksumMode::Enabled))
            .send()
            .await
            .map_err(storage_error)?;
        let metadata = ObjectMetadata::new(
            response.content_length(),
            response.version_id(),
            response.e_tag(),
            response.checksum_sha256(),
        )?;
        if metadata.size > max_bytes {
            return Err(Error::Length);
        }
        if let Some(r) = range {
            let (range_header, total) = response
                .content_range()
                .and_then(|value| value.strip_prefix("bytes "))
                .and_then(|value| value.split_once('/'))
                .ok_or(Error::Integrity)?;
            if range_header != format!("{}-{}", r.start, r.end)
                || !total.parse::<u64>().is_ok_and(|n| n > r.end)
                || metadata.size != r.end - r.start + 1
            {
                return Err(Error::Integrity);
            }
        }
        Ok(Download {
            metadata,
            body: response.body,
            timeout: self.timeout,
        })
    }

    pub async fn delete(
        &self,
        key: &ObjectKey,
        version: Option<&ObjectVersion>,
    ) -> Result<(), Error> {
        self.client
            .delete_object()
            .bucket(&self.bucket)
            .key(key.as_str())
            .set_version_id(version.map(|id| id.as_str().to_owned()))
            .send()
            .await
            .map_err(storage_error)?;
        Ok(())
    }

    pub async fn presign_get(
        &self,
        key: &ObjectKey,
        version: Option<&ObjectVersion>,
        ttl: Duration,
    ) -> Result<PresignedRequest, Error> {
        self.signer
            .get_object()
            .bucket(&self.bucket)
            .key(key.as_str())
            .set_version_id(version.map(|id| id.as_str().to_owned()))
            .presigned(presign(ttl)?)
            .await
            .map_err(storage_error)
    }

    pub async fn presign_put_if_absent(
        &self,
        key: &ObjectKey,
        size: u64,
        sha256: &[u8; 32],
        ttl: Duration,
    ) -> Result<PresignedRequest, Error> {
        self.signer
            .put_object()
            .bucket(&self.bucket)
            .key(key.as_str())
            .if_none_match("*")
            .content_length(i64::try_from(size).map_err(|_| Error::Length)?)
            .checksum_sha256(STANDARD.encode(sha256))
            .presigned(presign(ttl)?)
            .await
            .map_err(storage_error)
    }
}

fn presign(ttl: Duration) -> Result<PresigningConfig, Error> {
    if ttl.as_secs() == 0 || ttl > Duration::from_secs(3600) {
        return Err(Error::Configuration);
    }
    PresigningConfig::expires_in(ttl).map_err(|_| Error::Configuration)
}

fn storage_error<E>(error: aws_sdk_s3::error::SdkError<E>) -> Error {
    match error.raw_response().map(|r| r.status().as_u16()) {
        Some(401 | 403) => Error::Denied,
        Some(404) => Error::NotFound,
        Some(409) => Error::Conflict,
        Some(412) => Error::AlreadyExists,
        Some(416) => Error::Length,
        Some(400) => Error::Integrity,
        _ => Error::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_paths_require_canonical_segments() {
        assert!(ObjectKey::new("files/tenant-6/NOTE-00.bin").is_ok());
        for path in [
            "",
            "..",
            "/root",
            "root//a",
            "root/./a",
            "root/../a",
            "root/%2Fa",
            "a?b",
            "a\\b",
        ] {
            assert_eq!(ObjectKey::new(path), Err(Error::ObjectReference), "{path}");
        }
    }

    #[test]
    fn signing_and_range_bounds_are_explicit() {
        assert!(presign(Duration::from_secs(60)).is_ok());
        assert!(presign(Duration::ZERO).is_err());
        assert!(presign(Duration::from_secs(3601)).is_err());
        assert!(ObjectRange::inclusive(1, 0).is_err());
        assert!(ObjectRange::inclusive(0, u64::MAX).is_err());
    }

    #[test]
    fn endpoints_reject_plaintext_remote_hosts_and_secrets() {
        assert!(endpoint(Some("http://127.0.0.1:9000")).is_ok());
        assert!(endpoint(Some("https://objects.example.test")).is_ok());
        for value in [
            "http://objects.example.test",
            "https://user:secret@example.test",
            "https://example.test/path",
            "https://example.test?token=secret",
        ] {
            assert_eq!(endpoint(Some(value)), Err(Error::Configuration));
        }
    }
}
