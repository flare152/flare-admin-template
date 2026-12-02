//! Command receipt lookup. The unit of work commits the payload digest and the exact
//! successful response with its business effects, so a lost reply remains replayable.
use super::map_error;
use crate::{Error, Result};
use serde_json::Value;
use sqlx::PgPool;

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
