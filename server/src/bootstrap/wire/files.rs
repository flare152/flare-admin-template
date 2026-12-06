use flare_admin_files::api::BytesStore;

#[derive(Clone, Copy)]
pub enum Backend {
    Postgres,
    #[cfg(feature = "files-s3")]
    S3,
}

impl Backend {
    pub fn from_env() -> anyhow::Result<Self> {
        match std::env::var("FLARE_FILES_BACKEND") {
            Err(std::env::VarError::NotPresent) => Ok(Self::Postgres),
            Ok(value) if value == "postgres" => Ok(Self::Postgres),
            #[cfg(feature = "files-s3")]
            Ok(value) if value == "s3" => Ok(Self::S3),
            #[cfg(not(feature = "files-s3"))]
            Ok(value) if value == "s3" => {
                anyhow::bail!("FLARE_FILES_BACKEND=s3 requires the files-s3 Cargo feature")
            }
            _ => anyhow::bail!("FLARE_FILES_BACKEND must be postgres or s3"),
        }
    }

    pub(crate) fn schema(self) -> Option<&'static str> {
        match self {
            Self::Postgres => None,
            #[cfg(feature = "files-s3")]
            Self::S3 => Some(flare_admin_files::api::S3_SCHEMA),
        }
    }

    pub(crate) fn seeds(self) -> Option<&'static str> {
        match self {
            Self::Postgres => None,
            #[cfg(feature = "files-s3")]
            Self::S3 => Some(flare_admin_files::api::S3_SEEDS),
        }
    }

    pub async fn connect(self) -> anyhow::Result<BytesStore> {
        match self {
            Self::Postgres => Ok(BytesStore::Postgres),
            #[cfg(feature = "files-s3")]
            Self::S3 => {
                let store = s3()?;
                store.require_versioning().await?;
                Ok(BytesStore::S3(store))
            }
        }
    }
}

#[cfg(feature = "files-s3")]
fn s3() -> anyhow::Result<flare_admin_storage_s3::api::S3Store> {
    use flare_admin_storage_s3::api::{Credentials, S3Store, Settings};
    use std::{env, time::Duration};
    use zeroize::Zeroizing;

    fn required(name: &str) -> anyhow::Result<String> {
        env::var(name)
            .ok()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| anyhow::anyhow!("missing {name}"))
    }
    fn secret(name: &str) -> anyhow::Result<String> {
        let bad = || anyhow::anyhow!("{name} requires a nonempty env: or file: reference");
        let source = Zeroizing::new(required(name)?);
        let (kind, reference) = source.split_once(':').ok_or_else(bad)?;
        let material = match kind {
            "env" => env::var(reference).ok(),
            "file" => std::fs::read_to_string(reference).ok(),
            _ => None,
        };
        let material = Zeroizing::new(material.ok_or_else(bad)?);
        let value = material.trim();
        anyhow::ensure!(!value.is_empty(), "{name} resolved to an empty credential");
        Ok(value.to_owned())
    }

    let config = Settings {
        bucket: required("FLARE_FILES_S3_BUCKET")?,
        region: env::var("FLARE_FILES_S3_REGION").unwrap_or_else(|_| "us-east-1".to_owned()),
        endpoint: env::var("FLARE_FILES_S3_ENDPOINT").ok(),
        public_endpoint: None,
        path_style: match env::var("FLARE_FILES_S3_PATH_STYLE").as_deref() {
            Ok("true") => true,
            Ok("false") | Err(env::VarError::NotPresent) => false,
            _ => anyhow::bail!("FLARE_FILES_S3_PATH_STYLE must be true or false"),
        },
        timeout: Duration::from_secs(15),
    };
    Ok(S3Store::new(
        config,
        Credentials::new(
            secret("FLARE_FILES_S3_ACCESS_KEY")?,
            secret("FLARE_FILES_S3_SECRET_KEY")?,
            None,
            None,
            "flare-admin-files",
        ),
    )?)
}
