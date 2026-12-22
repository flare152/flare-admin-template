//! Shared adapter error mapping and the platform's runtime connection options. Domain crates never
//! depend on SQLx errors.
pub mod consumer_health;
pub mod id_lease;
pub mod idempotency;
pub mod initial_schema;
pub mod purge;
pub mod schema_history;
pub mod unit_of_work;
use std::str::FromStr;

use sqlx::postgres::PgConnectOptions;

/// The serving and bootstrap pools' search_path. Platform SQL names every relation as
/// `schema.table` (checked by `scripts/check-architecture.py`); only built-ins and the shared
/// `public` helpers (such as `ms_now()`) resolve through the path.
pub const RUNTIME_SEARCH_PATH: &str = "pg_catalog,public";

/// Connection options of the serving and bootstrap pools: `url` with [`RUNTIME_SEARCH_PATH`] as a
/// startup option, set last so it wins over any inherited one. The initializer's pool never uses
/// them.
pub fn runtime_connect_options(url: &str) -> Result<PgConnectOptions, sqlx::Error> {
    Ok(PgConnectOptions::from_str(url)?.options([("search_path", RUNTIME_SEARCH_PATH)]))
}

pub fn map_error(e: sqlx::Error) -> flare_admin_kernel::Error {
    if let sqlx::Error::Database(d) = &e {
        if d.is_unique_violation() {
            return flare_admin_kernel::Error::Conflict("error.record.duplicate".into());
        }
        if d.is_foreign_key_violation() {
            return flare_admin_kernel::Error::bad("error.record.referenced");
        }
    }
    tracing::error!(error=%e,"database operation failed");
    flare_admin_kernel::Error::Unavailable
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_options_carry_the_search_path_after_url_options() {
        let options =
            runtime_connect_options("postgres://runtime@localhost:5432/platform").unwrap();
        assert_eq!(options.get_database(), Some("platform"));
        let startup = options.get_options().unwrap();
        assert!(startup.ends_with("-c search_path=pg_catalog,public"));
        assert!(runtime_connect_options("not a url").is_err());
    }
}
