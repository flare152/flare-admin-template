//! Command receipt lookup. The unit of work commits the payload digest and the exact
//! successful response with its business effects, so a lost reply remains replayable.
use super::map_error;
use crate::{Error, Result};
use serde::de::DeserializeOwned;
use serde_json::Value;
use sqlx::PgPool;
use std::future::Future;

/// Who and what the key belongs to. Keys never collide across actors, tenants or operations.
pub struct CommandKey<'a> {
    pub scope: &'a str,
    pub operation: &'a str,
    pub key: &'a str,
    /// Digest of the request payload; the same key with another digest is refused.
    pub digest: &'a str,
}

/// The owned form of [`CommandKey`] that a unit of work carries.
#[derive(Clone, Debug)]
pub struct OwnedCommandKey {
    pub scope: String,
    pub operation: String,
    pub key: String,
    pub digest: String,
}

pub enum Lookup {
    /// The key is new: run the command inside [`super::unit_of_work::with_command`].
    Fresh,
    /// The command already finished with this answer: return it again.
    Replay { status: u16, body: Value },
}

#[derive(Clone)]
pub struct IdempotencyStore {
    pool: PgPool,
}

impl IdempotencyStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Runs an owner command and returns its committed outcome on retry. The owner
    /// must reserve and stage the response in the same transaction as its effects.
    pub async fn execute<T: DeserializeOwned>(
        &self,
        key: OwnedCommandKey,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        let command = CommandKey {
            scope: &key.scope,
            operation: &key.operation,
            key: &key.key,
            digest: &key.digest,
        };
        if let Lookup::Replay { status, body } = self.lookup(&command).await? {
            return decode_response(status, body);
        }
        let (result, staged) = super::unit_of_work::with_command(key.clone(), work).await;
        match result {
            Ok(result) if staged => Ok(result),
            Ok(_) => {
                tracing::error!(operation = %key.operation, "command did not stage a receipt");
                Err(Error::Unavailable)
            }
            Err(error) => match self.lookup(&command).await? {
                Lookup::Replay { status, body } => decode_response(status, body),
                Lookup::Fresh => Err(error),
            },
        }
    }

    pub async fn lookup(&self, key: &CommandKey<'_>) -> Result<Lookup> {
        let row: Option<(String, Option<i32>, Option<Value>)> = sqlx::query_as(
            "SELECT request_digest,response_status,response_body FROM platform_kernel.flare_command_idempotency \
             WHERE scope=$1 AND operation=$2 AND idempotency_key=$3",
        )
        .bind(key.scope)
        .bind(key.operation)
        .bind(key.key)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_error)?;
        match row {
            Some((digest, _, _)) if digest != key.digest => Err(Error::Conflict(
                "idempotency key was used for another request".into(),
            )),
            Some((_, Some(status), Some(body))) => Ok(Lookup::Replay {
                status: u16::try_from(status).map_err(|_| Error::Unavailable)?,
                body,
            }),
            Some(_) => Err(Error::Unavailable),
            None => Ok(Lookup::Fresh),
        }
    }
}

fn decode_response<T: DeserializeOwned>(status: u16, mut body: Value) -> Result<T> {
    if status != 200 {
        return Err(Error::Unavailable);
    }
    let data = body
        .as_object_mut()
        .and_then(|body| body.remove("data"))
        .ok_or(Error::Unavailable)?;
    serde_json::from_value(data).map_err(|_| Error::Unavailable)
}
