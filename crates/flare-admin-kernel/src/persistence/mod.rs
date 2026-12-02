//! Shared adapter error mapping and the platform's runtime connection options. Domain crates never
//! depend on SQLx errors.
pub mod consumer_health;
pub mod id_lease;
pub mod idempotency;
pub mod initial_schema;
pub mod purge;
pub mod unit_of_work;
use std::str::FromStr;

use sqlx::postgres::PgConnectOptions;

/// The runtime search_path bridge (v4 R4-2c, removed once every context qualifies its SQL):
/// unqualified platform SQL resolves across the context schemas of the initial model. `public`
/// comes first so that any unqualified CREATE lands in public, never in a context schema. Table
/// names are unique across these schemas, so resolution is unambiguous.
pub const BRIDGE_SEARCH_PATH: &str = "public,platform_iam,platform_catalog,platform_audit,platform_kernel,platform_notices,platform_dictionary,platform_files,platform_asset";

/// Connection options of the serving and bootstrap pools: `url` with [`BRIDGE_SEARCH_PATH`] as a
/// startup option, set last so it wins over any inherited one. The initializer's pool never uses
/// them.
pub fn runtime_connect_options(url: &str) -> Result<PgConnectOptions, sqlx::Error> {
    Ok(PgConnectOptions::from_str(url)?.options([("search_path", BRIDGE_SEARCH_PATH)]))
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
    fn bridge_puts_public_first_then_each_context_once() {
        let schemas: Vec<&str> = BRIDGE_SEARCH_PATH.split(',').collect();
        assert_eq!(schemas.first(), Some(&"public"));
        let mut contexts: Vec<&str> = schemas[1..].to_vec();
        contexts.sort_unstable();
        assert_eq!(
            contexts,
            [
                "platform_asset",
                "platform_audit",
                "platform_catalog",
                "platform_dictionary",
                "platform_files",
                "platform_iam",
                "platform_kernel",
                "platform_notices"
            ]
        );
    }

    #[test]
    fn runtime_options_carry_the_bridge_after_url_options() {
        let options =
            runtime_connect_options("postgres://runtime@localhost:5432/platform").unwrap();
        assert_eq!(options.get_database(), Some("platform"));
        let startup = options.get_options().unwrap();
        assert!(startup.ends_with(&format!("-c search_path={BRIDGE_SEARCH_PATH}")));
        assert!(runtime_connect_options("not a url").is_err());
    }
}
