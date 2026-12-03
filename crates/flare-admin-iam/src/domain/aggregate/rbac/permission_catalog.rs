//! The host's code-owned permission catalog: the reviewed codes, their facts and the built-in
//! role rules. The host embeds the document and injects the parsed catalog through `IamHost`;
//! IAM never reads a catalog file of its own. Parsing validates once, so every reader trusts it.
use super::builtin_roles::{BuiltinRoles, PermissionFacts, RoleRule};
use crate::IamCoreError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// The receiver's per-role bound on permission codes. A catalog over it could not be compiled
/// into a role that holds every code (the platform administrator), so parsing refuses it.
pub const MAX_PERMISSIONS_PER_ROLE: usize = 1024;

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

/// One catalog code as the permission directory read model shows it.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Entry {
    pub code: String,
    pub read_only: bool,
    pub platform_only: bool,
}

#[derive(Deserialize)]
struct Route {
    permission: String,
}

/// A validated permission catalog (`flare.admin.permissions/v1`).
#[derive(Debug)]
pub struct PermissionCatalog {
    digest: String,
    codes: Vec<String>,
    entries: Vec<Entry>,
    roles: BuiltinRoles,
    platform_only_roots: Vec<String>,
}

fn invalid(message: &str) -> IamCoreError {
    IamCoreError::Validation(message.into())
}

impl PermissionCatalog {
    /// Validates the document once: schema and version, built-in role rules, unique well-formed
    /// codes, every route on a catalog code, and no implicit retirement.
    pub fn parse(document: &'static str) -> Result<Self, IamCoreError> {
        let directory: Directory = serde_json::from_str(document)
            .map_err(|_| invalid("invalid admin permission directory"))?;
        if directory.schema != "flare.admin.permissions/v1" || directory.version != 1 {
            return Err(invalid("unsupported admin permission directory"));
        }
        let roles = BuiltinRoles::parse(directory.builtin_roles)?;
        if directory.permissions.is_empty()
            || directory.permissions.len() > MAX_PERMISSIONS_PER_ROLE
        {
            return Err(invalid("admin permission directory count invalid"));
        }
        // Retirement needs an explicit migration, never an accidental catalog deletion.
        if !directory.retired_codes.is_empty() {
            return Err(invalid("permission retirement requires a migration"));
        }
        let mut codes = BTreeSet::new();
        for entry in &directory.permissions {
            let code = &entry.code;
            let valid = !code.is_empty()
                && code.len() <= 200
                && code
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b":_-".contains(&b))
                && code.as_bytes()[0].is_ascii_alphanumeric();
            if !valid || !codes.insert(code.clone()) {
                return Err(invalid("invalid or duplicated admin permission code"));
            }
        }
        if directory.routes.is_empty()
            || !directory
                .routes
                .iter()
                .all(|r| codes.contains(&r.permission))
        {
            return Err(invalid("admin route refers to an absent permission code"));
        }
        let mut entries = directory.permissions;
        entries.sort_by(|a, b| a.code.cmp(&b.code));
        Ok(Self {
            digest: format!("{:x}", Sha256::digest(document.as_bytes())),
            codes: codes.into_iter().collect(),
            entries,
            roles,
            platform_only_roots: directory.platform_only_roots,
        })
    }

    /// SHA-256 of the document; the database records the catalog it was synchronized to.
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// Every catalog code, sorted.
    pub fn codes(&self) -> &[String] {
        &self.codes
    }

    /// Code-owned read model, sorted by code. Menu metadata and mutable DB rows are not part
    /// of it; no caller may alter the catalog's authority.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Reviewed rules for the persisted built-in roles. Loading them grants nothing; the
    /// initializer and the tenant provisioner persist the result.
    pub fn builtin_roles(&self) -> &BuiltinRoles {
        &self.roles
    }

    /// Classifies persisted codes from the catalog. Unknown codes are not guessed to be
    /// read-only. Reserved subtrees stay platform-only even for a code absent from the catalog.
    pub fn facts_for_codes(
        &self,
        persisted: impl IntoIterator<Item = String>,
    ) -> BTreeMap<String, PermissionFacts> {
        let known: BTreeMap<&str, PermissionFacts> = self
            .entries
            .iter()
            .map(|entry| {
                (
                    entry.code.as_str(),
                    PermissionFacts {
                        read_only: Some(entry.read_only),
                        platform_only: entry.platform_only,
                    },
                )
            })
            .collect();
        persisted
            .into_iter()
            .map(|code| {
                let mut facts = known.get(code.as_str()).copied().unwrap_or_default();
                facts.platform_only |= self.under_platform_only_root(&code);
                (code, facts)
            })
            .collect()
    }

    fn under_platform_only_root(&self, code: &str) -> bool {
        let lower = code.to_lowercase();
        self.platform_only_roots.iter().any(|root| {
            lower == *root
                || lower
                    .strip_prefix(root.as_str())
                    .is_some_and(|tail| tail.starts_with(':'))
        })
    }

    /// Codes a host grants tenant roles beyond the catalog (`RoleGrants::codes`), checked
    /// before they reach an authority: at most [`MAX_PERMISSIONS_PER_ROLE`], each well formed
    /// (1-200 bytes of `[A-Za-z0-9:_@.-]`, starting alphanumeric), none a catalog code, none
    /// under a platform-only root and none an IAM platform RBAC code. A host cannot mint
    /// catalog or platform authority through its grants.
    pub fn check_extra_grants(&self, codes: &BTreeSet<String>) -> Result<(), IamCoreError> {
        if codes.len() > MAX_PERMISSIONS_PER_ROLE {
            return Err(invalid("host grants exceed the per-role bound"));
        }
        for code in codes {
            let shaped = !code.is_empty()
                && code.len() <= 200
                && code.as_bytes()[0].is_ascii_alphanumeric()
                && code
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b":_@.-".contains(&b));
            if !shaped
                || self.codes.binary_search(code).is_ok()
                || self.under_platform_only_root(code)
                || super::tenant_permission_pool_forbidden_code(code)
            {
                return Err(invalid("host grant is not an extension code"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(permissions: &[&str], routes: &[&str], roots: &[&str]) -> &'static str {
        let value = serde_json::json!({"schema":"flare.admin.permissions/v1","version":1,
            "permissions":permissions.iter().map(|code|serde_json::json!({"code":code,"read_only":code.ends_with(":read"),"platform_only":false})).collect::<Vec<_>>(),
            "routes":routes.iter().map(|code|serde_json::json!({"permission":code})).collect::<Vec<_>>(),
            "builtin_roles":[{"key":"test","name":"test","scope_type":"platform",
                "restrict_to_pool":false,"allow":[{"kind":"read"}],"deny":[]}],
            "retired_codes":[],"platform_only_roots":roots});
        Box::leak(value.to_string().into_boxed_str())
    }

    #[test]
    fn a_valid_catalog_parses_once_and_sorts_its_entries() {
        let catalog = PermissionCatalog::parse(document(&["b:read", "a"], &["a"], &[])).unwrap();
        assert_eq!(catalog.codes(), ["a", "b:read"]);
        assert_eq!(catalog.entries()[0].code, "a");
        assert_eq!(catalog.digest().len(), 64);
        assert_eq!(catalog.builtin_roles().rules().count(), 1);
    }

    #[test]
    fn a_catalog_must_fit_in_one_role() {
        let codes: Vec<String> = (0..=MAX_PERMISSIONS_PER_ROLE)
            .map(|i| format!("c{i:04}"))
            .collect();
        let all: Vec<&str> = codes.iter().map(String::as_str).collect();
        assert!(PermissionCatalog::parse(document(&all, &["c0000"], &[])).is_err());
        let fits = &all[..MAX_PERMISSIONS_PER_ROLE];
        assert!(PermissionCatalog::parse(document(fits, &["c0000"], &[])).is_ok());
    }

    #[test]
    fn host_grants_cannot_mint_catalog_or_platform_codes() {
        let catalog =
            PermissionCatalog::parse(document(&["a:read"], &["a:read"], &["platform"])).unwrap();
        let set = |codes: &[&str]| codes.iter().map(|c| c.to_string()).collect::<BTreeSet<_>>();
        assert!(catalog.check_extra_grants(&set(&[])).is_ok());
        assert!(
            catalog
                .check_extra_grants(&set(&["ext:op@201", "plugin:x:y"]))
                .is_ok()
        );
        for bad in [
            "a:read",
            "platform",
            "platform:anything",
            "admin:rbac:tenants:create",
            "",
            ":x",
            "ext op",
            "ext\nop",
        ] {
            assert!(catalog.check_extra_grants(&set(&[bad])).is_err(), "{bad:?}");
        }
        let many: Vec<String> = (0..=MAX_PERMISSIONS_PER_ROLE)
            .map(|i| format!("e{i}"))
            .collect();
        assert!(
            catalog
                .check_extra_grants(&many.into_iter().collect())
                .is_err()
        );
    }

    #[test]
    fn invalid_duplicate_and_unreferenced_codes_fail_closed() {
        assert!(PermissionCatalog::parse(document(&["x", "x"], &["x"], &[])).is_err());
        assert!(PermissionCatalog::parse(document(&["x"], &["absent"], &[])).is_err());
        for invalid in ["", ":root", "space code", "*", "../escape"] {
            assert!(PermissionCatalog::parse(document(&[invalid], &[invalid], &[])).is_err());
        }
    }

    #[test]
    fn missing_unsupported_and_implicit_retirement_are_rejected() {
        assert!(PermissionCatalog::parse("{}").is_err());
        let mut value: serde_json::Value =
            serde_json::from_str(document(&["x"], &["x"], &[])).unwrap();
        value["version"] = 2.into();
        assert!(PermissionCatalog::parse(Box::leak(value.to_string().into_boxed_str())).is_err());
        value["version"] = 1.into();
        value["retired_codes"] = serde_json::json!(["old"]);
        assert!(PermissionCatalog::parse(Box::leak(value.to_string().into_boxed_str())).is_err());
    }

    #[test]
    fn unknown_codes_are_not_read_and_reserved_subtrees_stay_platform_only() {
        let catalog =
            PermissionCatalog::parse(document(&["a:read"], &["a:read"], &["admin:rbac:tenants"]))
                .unwrap();
        let facts = catalog.facts_for_codes([
            "a:read".into(),
            "im:users:read".into(),
            "admin:rbac:tenants:future".into(),
            "admin:rbac:tenants-extra".into(),
        ]);
        assert_eq!(facts["a:read"].read_only, Some(true));
        assert_eq!(facts["im:users:read"].read_only, None);
        assert!(facts["admin:rbac:tenants:future"].platform_only);
        assert!(!facts["admin:rbac:tenants-extra"].platform_only);
    }
}
