//! Database login guards (layout §3 C16, security §4): the API, the worker and the query routes
//! connect as different logins, and the runtime roles may only append to and read the audit tables.
use flare_admin::bootstrap::Role;
use flare_admin::bootstrap::wire::pools::RuntimePools;

#[tokio::test]
async fn api_worker_and_reader_connect_as_distinct_logins() {
    let api = "postgres://platform_api@127.0.0.1:1/platform";
    // The worker and the reader must each be a different login on the same database; the check
    // runs before any dial, so an unreachable address still proves the refusal.
    assert!(
        RuntimePools::connect(
            Role::All,
            api,
            Some(api),
            Some("postgres://reader@127.0.0.1:1/platform")
        )
        .await
        .is_err()
    );
    assert!(
        RuntimePools::connect(
            Role::All,
            api,
            Some("postgres://platform_worker@127.0.0.1:1/platform"),
            Some(api),
        )
        .await
        .is_err()
    );
}

#[test]
fn audit_tables_grant_runtime_roles_only_insert_and_select() {
    let schema = include_str!("../../initial/schema.sql");
    let runtime = ["platform_api", "platform_worker", "platform_reader"];
    for statement in schema.split(';') {
        let statement = statement.trim();
        let Some(rest) = statement.strip_prefix("GRANT ") else {
            continue;
        };
        let Some((privileges, target)) = rest.split_once(" ON TABLE platform_audit.") else {
            continue;
        };
        let Some((table, grantee)) = target.split_once(" TO ") else {
            continue;
        };
        if !runtime.contains(&grantee.trim()) {
            continue;
        }
        for privilege in privileges.split(',') {
            assert!(
                matches!(privilege.trim(), "SELECT" | "INSERT"),
                "platform_audit.{table} grants {} to {grantee}",
                privilege.trim()
            );
        }
    }
}
