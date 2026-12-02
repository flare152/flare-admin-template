//! IAM-owned code directory synchronization; no implicit role or employee grants.
use crate::domain::aggregate::rbac::builtin_roles::{BuiltinRoles, PermissionFacts, RoleRule};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Postgres, Transaction, pool::PoolConnection};
use std::collections::{BTreeMap, BTreeSet};

pub const DOCUMENT: &str =
    include_str!("../../../../../../../contracts/admin/permissions.catalog.json");

#[derive(Deserialize)]
struct Directory {
    schema: String,
    version: u32,
    permissions: Vec<Entry>,
    routes: Vec<Route>,
    retired_codes: Vec<String>,
    builtin_roles: Vec<RoleRule>,
    platform_only_roots: Vec<String>,
}
#[derive(Deserialize, serde::Serialize)]
pub struct Entry {
    pub code: String,
    pub read_only: bool,
    pub platform_only: bool,
}
#[derive(Deserialize)]
struct Route {
    permission: String,
}

fn codes(document: &str) -> anyhow::Result<Vec<String>> {
    let directory: Directory = serde_json::from_str(document)
        .map_err(|_| anyhow::anyhow!("invalid embedded admin permission directory"))?;
    anyhow::ensure!(
        directory.schema == "flare.admin.permissions/v1" && directory.version == 1,
        "unsupported admin permission directory"
    );
    BuiltinRoles::parse(directory.builtin_roles)?;
    anyhow::ensure!(
        !directory.permissions.is_empty() && directory.permissions.len() <= 8192,
        "admin permission directory count invalid"
    );
    // Retirement needs an explicit migration, never an accidental catalog deletion.
    anyhow::ensure!(
        directory.retired_codes.is_empty(),
        "permission retirement requires a migration"
    );
    let mut codes = BTreeSet::new();
    for entry in directory.permissions {
        anyhow::ensure!(
            !entry.code.is_empty()
                && entry.code.len() <= 200
                && entry
                    .code
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b":_-".contains(&b))
                && entry.code.as_bytes()[0].is_ascii_alphanumeric()
                && codes.insert(entry.code),
            "invalid or duplicated admin permission code"
        );
    }
    anyhow::ensure!(
        !directory.routes.is_empty()
            && directory
                .routes
                .iter()
                .all(|r| codes.contains(&r.permission)),
        "admin route refers to an absent permission code"
    );
    Ok(codes.into_iter().collect())
}

pub fn digest() -> String {
    format!("{:x}", Sha256::digest(DOCUMENT.as_bytes()))
}

/// Code-owned read model. Menu metadata and mutable DB route rules are not a
/// product permission directory; no caller may alter the embedded authority.
pub fn entries() -> anyhow::Result<Vec<Entry>> {
    let directory: Directory = serde_json::from_str(DOCUMENT)
        .map_err(|_| anyhow::anyhow!("invalid embedded admin permission directory"))?;
    let mut entries = directory.permissions;
    entries.sort_by(|a, b| a.code.cmp(&b.code));
    Ok(entries)
}

/// Reviewed product rules embedded alongside the code directory. Loading these
/// rules is not an employee grant; R4-3c's migrator/provisioner persists the result.
pub fn builtin_roles() -> anyhow::Result<BuiltinRoles> {
    let directory: Directory = serde_json::from_str(DOCUMENT)
        .map_err(|_| anyhow::anyhow!("invalid embedded admin permission directory"))?;
    Ok(BuiltinRoles::parse(directory.builtin_roles)?)
}

/// Classifies persisted codes from the reviewed directory. Legacy/menu codes
/// are not guessed to be read-only. Reserved subtrees remain platform-only even
/// for an old/custom code absent from the current route inventory.
pub fn facts_for_codes(
    persisted: impl IntoIterator<Item = String>,
) -> anyhow::Result<BTreeMap<String, PermissionFacts>> {
    let directory: Directory = serde_json::from_str(DOCUMENT)
        .map_err(|_| anyhow::anyhow!("invalid embedded admin permission directory"))?;
    let known: BTreeMap<_, _> = directory
        .permissions
        .into_iter()
        .map(|entry| {
            (
                entry.code,
                PermissionFacts {
                    read_only: Some(entry.read_only),
                    platform_only: entry.platform_only,
                },
            )
        })
        .collect();
    Ok(persisted
        .into_iter()
        .map(|code| {
            let mut facts = known.get(&code).copied().unwrap_or_default();
            let lower = code.to_lowercase();
            facts.platform_only |= directory.platform_only_roots.iter().any(|root| {
                lower == *root
                    || lower
                        .strip_prefix(root)
                        .is_some_and(|tail| tail.starts_with(':'))
            });
            (code, facts)
        })
        .collect())
}

async fn matches(connection: &mut PgConnection, expected: &[String]) -> anyhow::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM platform_iam.catalog_state
         WHERE singleton AND catalog_sha256=$1)
         AND NOT EXISTS(SELECT 1 FROM unnest($2::text[]) expected(code)
          WHERE NOT EXISTS(SELECT 1 FROM platform_iam.flare_iam_permissions p WHERE p.code=expected.code))",
    )
    .bind(digest()).bind(expected).fetch_one(connection).await
    .map_err(|_| anyhow::anyhow!("admin permission directory state unavailable"))
}

/// External runtimes only SELECT; a stale/missing catalog requires the migrator.
pub async fn validate(connection: &mut PgConnection) -> anyhow::Result<()> {
    anyhow::ensure!(
        matches(connection, &codes(DOCUMENT)?).await?,
        "admin permission directory differs; run the one-shot migrator"
    );
    Ok(())
}

/// Consumes the migrator's SAME connection after SQLx DDL. Data and hash commit together.
/// Existing names/menu metadata and permissions referenced by bindings are never removed.
/// A matching replay does not allocate IDs, change timestamps or rewrite the state row.
/// The owned connection is retired on completion/error/cancellation. A cancelled SQLx
/// query can leave unread protocol responses, so it must not be returned for reuse.
pub async fn sync(mut connection: PoolConnection<Postgres>) -> anyhow::Result<()> {
    connection.close_on_drop();
    sync_connection(&mut connection).await
}

async fn sync_connection(connection: &mut PgConnection) -> anyhow::Result<()> {
    let expected = codes(DOCUMENT)?;
    if matches(connection, &expected).await? {
        return Ok(());
    }
    let mut tx = connection.begin().await?;
    sync_in_transaction(&mut tx).await?;
    tx.commit()
        .await
        .map_err(|_| anyhow::anyhow!("permission directory commit unconfirmed"))
}

/// Initial schema and its code-owned directory commit together. Does not create
/// a user, bind roles, commit the caller's transaction or repair old prototypes.
pub async fn sync_in_transaction(tx: &mut Transaction<'_, Postgres>) -> anyhow::Result<()> {
    let expected = codes(DOCUMENT)?;
    // This is our owned transaction, not a borrowed application UOW. Keep stricter
    // inherited limits while avoiding an unbounded advisory/table lock wait.
    sqlx::query(
        "SELECT set_config('lock_timeout',LEAST(COALESCE(NULLIF((SELECT setting::bigint
          FROM pg_catalog.pg_settings WHERE name='lock_timeout'),0),2000),2000)::text,true),
         set_config('statement_timeout',LEAST(COALESCE(NULLIF((SELECT setting::bigint
          FROM pg_catalog.pg_settings WHERE name='statement_timeout'),0),5000),5000)::text,true)",
    )
    .execute(&mut **tx)
    .await
    .map_err(|_| anyhow::anyhow!("permission directory budget unavailable"))?;
    sqlx::query("SELECT pg_advisory_xact_lock(5065494824365673543)")
        .execute(&mut **tx)
        .await
        .map_err(|_| anyhow::anyhow!("permission directory synchronization unavailable"))?;
    // Serialize directory writers before the absent-code checks; retain existing metadata.
    sqlx::query("LOCK TABLE platform_iam.flare_iam_permissions IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut **tx)
        .await
        .map_err(|_| anyhow::anyhow!("permission directory synchronization unavailable"))?;
    if !matches(tx, &expected).await? {
        sqlx::query(
            "INSERT INTO platform_iam.flare_iam_permissions(code,name,resource_type,visible)
             SELECT expected.code,expected.code,'api',false FROM unnest($1::text[]) expected(code)
             WHERE NOT EXISTS(SELECT 1 FROM platform_iam.flare_iam_permissions p WHERE p.code=expected.code)
             ORDER BY expected.code COLLATE \"C\"",
        ).bind(&expected).execute(&mut **tx).await
            .map_err(|_| anyhow::anyhow!("permission directory synchronization unavailable"))?;
        sqlx::query(
            "INSERT INTO platform_iam.catalog_state(singleton,catalog_sha256) VALUES(true,$1)
             ON CONFLICT(singleton) DO UPDATE SET catalog_sha256=EXCLUDED.catalog_sha256,synced_at=public.ms_now()
             WHERE platform_iam.catalog_state.catalog_sha256 IS DISTINCT FROM EXCLUDED.catalog_sha256",
        ).bind(digest()).execute(&mut **tx).await
            .map_err(|_| anyhow::anyhow!("permission directory synchronization unavailable"))?;
        validate(tx).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn document(permissions: &[&str], routes: &[&str]) -> String {
        serde_json::json!({"schema":"flare.admin.permissions/v1","version":1,
            "permissions":permissions.iter().map(|code|serde_json::json!({"code":code,"read_only":false,"platform_only":false})).collect::<Vec<_>>(),
            "routes":routes.iter().map(|code|serde_json::json!({"permission":code})).collect::<Vec<_>>(),
            "builtin_roles":[{"key":"test","name":"test","scope_type":"platform",
                "restrict_to_pool":false,"allow":[{"kind":"read"}],"deny":[]}],
            "retired_codes":[],"platform_only_roots":[]}).to_string()
    }
    #[test]
    fn embedded_directory_covers_every_declared_route() {
        assert!(!codes(DOCUMENT).unwrap().is_empty());
        assert_eq!(digest().len(), 64);
    }
    #[test]
    fn invalid_duplicate_and_unreferenced_codes_fail_closed() {
        assert!(codes(&document(&["x", "x"], &["x"])).is_err());
        assert!(codes(&document(&["x"], &["absent"])).is_err());
        for invalid in ["", ":root", "space code", "*", "../escape"] {
            assert!(codes(&document(&[invalid], &[invalid])).is_err());
        }
    }
    #[test]
    fn missing_unsupported_and_implicit_retirement_are_rejected() {
        assert!(codes("{}").is_err());
        let mut value: serde_json::Value = serde_json::from_str(&document(&["x"], &["x"])).unwrap();
        value["version"] = 2.into();
        assert!(codes(&value.to_string()).is_err());
        value["version"] = 1.into();
        value["retired_codes"] = serde_json::json!(["old"]);
        assert!(codes(&value.to_string()).is_err());
    }

    #[test]
    fn unknown_metadata_is_not_read_and_reserved_subtrees_stay_platform_only() {
        let facts = facts_for_codes([
            "im:users:read".into(),
            "admin:rbac:tenants:future".into(),
            "admin:rbac:tenants-extra".into(),
        ])
        .unwrap();
        assert_eq!(facts["im:users:read"].read_only, None);
        assert!(facts["admin:rbac:tenants:future"].platform_only);
        assert!(!facts["admin:rbac:tenants-extra"].platform_only);
    }
}
