//! Health counters of the inbound MQ consumers (`platform_kernel.consumer_health`): how many
//! messages a consumer recorded or rejected and when it last received one. Operational state, not
//! an audit record.
use super::map_error;
use crate::Result;
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};

/// Counts one recorded message, in the transaction that recorded it.
pub async fn recorded(tx: &mut Transaction<'_, Postgres>, consumer: &str) -> Result<()> {
    sqlx::query("INSERT INTO platform_kernel.consumer_health(name,recorded,last_received_at) VALUES($1,1,public.ms_now()) ON CONFLICT(name) DO UPDATE SET recorded=platform_kernel.consumer_health.recorded+1,last_received_at=EXCLUDED.last_received_at")
        .bind(consumer)
        .execute(&mut **tx)
        .await
        .map_err(map_error)?;
    Ok(())
}

/// Counts one message the consumer refused.
pub async fn rejected(pool: &PgPool, consumer: &str) -> Result<()> {
    sqlx::query("INSERT INTO platform_kernel.consumer_health(name,rejected,last_received_at) VALUES($1,1,public.ms_now()) ON CONFLICT(name) DO UPDATE SET rejected=platform_kernel.consumer_health.rejected+1,last_received_at=EXCLUDED.last_received_at")
        .bind(consumer)
        .execute(pool)
        .await
        .map_err(map_error)?;
    Ok(())
}

/// The consumer's counters with the time they were read; `None` before its first message.
pub async fn read(pool: &PgPool, consumer: &str) -> Result<Option<Value>> {
    sqlx::query_scalar("SELECT to_jsonb(h)||jsonb_build_object('observed_at',public.ms_now()) FROM platform_kernel.consumer_health h WHERE name=$1")
        .bind(consumer)
        .fetch_optional(pool)
        .await
        .map_err(map_error)
}
