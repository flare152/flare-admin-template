//! A command's unit of work: the one transaction its business writes, audit effects and
//! idempotency record commit in together (layout §3 C9, C16).
//!
//! The HTTP entry runs an idempotent command inside [`with_command`]; the first transaction the
//! command opens through [`begin`] reserves its key in that same transaction. A failed command
//! rolls the reservation back with its writes, so the client may retry with the same key; a
//! committed response can be staged by its owner in the same transaction.
use super::idempotency::OwnedCommandKey;
use super::map_error;
use crate::{Error, Result};
use serde::Serialize;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};

struct Pending {
    key: OwnedCommandKey,
    reserved: AtomicBool,
    response_staged: AtomicBool,
}

tokio::task_local! { static COMMAND: Pending; }

/// Runs `work` within the request’s command identity.
pub async fn with_command<F: Future>(key: OwnedCommandKey, work: F) -> (F::Output, bool) {
    let pending = Pending {
        key,
        reserved: AtomicBool::new(false),
        response_staged: AtomicBool::new(false),
    };
    COMMAND
        .scope(pending, async {
            let output = work.await;
            let staged = COMMAND.with(|pending| pending.response_staged.load(Ordering::SeqCst));
            (output, staged)
        })
        .await
}

/// The isolation level a unit of work runs at; without one it takes the server default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Isolation {
    ReadCommitted,
    RepeatableRead,
    Serializable,
}
impl Isolation {
    fn statement(self) -> &'static str {
        match self {
            Self::ReadCommitted => "SET TRANSACTION ISOLATION LEVEL READ COMMITTED",
            Self::RepeatableRead => "SET TRANSACTION ISOLATION LEVEL REPEATABLE READ",
            Self::Serializable => "SET TRANSACTION ISOLATION LEVEL SERIALIZABLE",
        }
    }
}

/// Opens a write transaction; inside [`with_command`] the first one also reserves the key.
pub async fn begin(pool: &PgPool) -> Result<Transaction<'static, Postgres>> {
    open(pool, None, true).await
}

/// [`begin`] at `isolation`: `SET TRANSACTION` is the transaction's first statement, ahead of
/// the key reservation.
pub async fn begin_with(
    pool: &PgPool,
    isolation: Isolation,
) -> Result<Transaction<'static, Postgres>> {
    open(pool, Some(isolation), true).await
}

/// A write transaction that never reserves a command key: worker paths that run outside any
/// request, even when a command's scope is around them.
pub async fn begin_unkeyed(pool: &PgPool) -> Result<Transaction<'static, Postgres>> {
    open(pool, None, false).await
}

async fn open(
    pool: &PgPool,
    isolation: Option<Isolation>,
    keyed: bool,
) -> Result<Transaction<'static, Postgres>> {
    let mut tx = pool.begin().await.map_err(map_error)?;
    if let Some(isolation) = isolation {
        sqlx::query(isolation.statement())
            .execute(&mut *tx)
            .await
            .map_err(map_error)?;
    }
    if keyed {
        reserve(&mut tx).await?;
    }
    Ok(tx)
}

/// Reserves the scoped command in an owner transaction after its transaction limits are set.
pub async fn reserve(tx: &mut Transaction<'_, Postgres>) -> Result<()> {
    let key = COMMAND
        .try_with(|pending| {
            (!pending.reserved.swap(true, Ordering::SeqCst)).then(|| pending.key.clone())
        })
        .ok()
        .flatten();
    if let Some(key) = key {
        let inserted = sqlx::query(
            "INSERT INTO platform_kernel.flare_command_idempotency(scope,operation,idempotency_key,request_digest) \
             VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
        )
        .bind(&key.scope)
        .bind(&key.operation)
        .bind(&key.key)
        .bind(&key.digest)
        .execute(&mut **tx)
        .await
        .map_err(map_error)?
        .rows_affected();
        if inserted == 0 {
            return Err(Error::Conflict(
                "idempotency key was already committed".into(),
            ));
        }
    }
    Ok(())
}

/// Stage the command's successful response before committing business writes and audit effects.
pub async fn stage_response(
    tx: &mut Transaction<'_, Postgres>,
    data: &impl Serialize,
) -> Result<()> {
    let Ok(Some(key)) = COMMAND.try_with(|pending| {
        pending
            .reserved
            .load(Ordering::SeqCst)
            .then(|| pending.key.clone())
    }) else {
        return Ok(());
    };
    #[derive(Serialize)]
    struct Response<'a, T> {
        code: u16,
        data: &'a T,
    }
    let body =
        serde_json::to_value(Response { code: 200, data }).map_err(|_| Error::Unavailable)?;
    let updated = sqlx::query(
        "UPDATE platform_kernel.flare_command_idempotency
            SET response_status=200,response_body=$5,completed_at=public.ms_now()
          WHERE scope=$1 AND operation=$2 AND idempotency_key=$3 AND request_digest=$4
            AND response_status IS NULL AND xmin = pg_current_xact_id()::xid",
    )
    .bind(&key.scope)
    .bind(&key.operation)
    .bind(&key.key)
    .bind(&key.digest)
    .bind(body)
    .execute(&mut **tx)
    .await
    .map_err(map_error)?
    .rows_affected();
    if updated != 1 {
        return Err(Error::Unavailable);
    }
    COMMAND.with(|pending| pending.response_staged.store(true, Ordering::SeqCst));
    Ok(())
}

/// The open transaction of a unit of work as application ports receive it: a port runs its reads
/// and writes inside the caller's transaction without the port naming the driver. Only adapters
/// reach the connection itself.
///
/// It is built only from an open transaction, of any depth: a savepoint opened with
/// `tx.begin()` serves as well as the outer transaction, and its rollback takes the port's
/// writes with it.
pub struct InTx<'t>(&'t mut PgConnection);
impl<'t> InTx<'t> {
    pub fn of(tx: &'t mut Transaction<'_, Postgres>) -> Self {
        Self(tx)
    }
    pub fn connection(&mut self) -> &mut PgConnection {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> OwnedCommandKey {
        OwnedCommandKey {
            scope: "1@platform".into(),
            operation: "POST /x".into(),
            key: "k".into(),
            digest: "d".into(),
        }
    }

    #[tokio::test]
    async fn a_command_that_opens_no_transaction_reserves_nothing() {
        let ((), staged) = with_command(key(), async {}).await;
        assert!(!staged);
    }
}
