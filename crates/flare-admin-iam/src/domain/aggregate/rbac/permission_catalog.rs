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

/// One route entry in `flare.admin.permissions/v1` used for exact allowlisted route-delta transitions.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogRouteEntry {
    pub method: String,
    pub path: String,
    pub permission: String,
    pub platform_only: bool,
    pub rpc: String,
    pub surface: String,
    pub write: bool,
}

/// Reviewed exact route delta allowed alongside `source_files` changes when persisted
/// permission codes, built-in roles, platform-only roots and retired codes are unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CatalogRouteDelta {
    pub added: Vec<CatalogRouteEntry>,
    pub removed: Vec<CatalogRouteEntry>,
}

/// Outcome of a controlled catalog state rotation so callers can emit distinct audit records
/// for applied transitions versus already-current no-op replays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogRotationOutcome {
    AlreadyCurrent,
    Rotated,
}

/// A reviewed change to source provenance with identical permission catalog contents.
pub struct CatalogMetadataRotation {
    previous_digest: String,
    pub(crate) current: PermissionCatalog,
}

impl CatalogMetadataRotation {
    pub fn parse(previous: &str, current: &'static str) -> Result<Self, IamCoreError> {
        let payload = |document: &str| -> Result<serde_json::Value, IamCoreError> {
            let mut value: serde_json::Value = serde_json::from_str(document)
                .map_err(|_| invalid("invalid admin permission directory"))?;
            let sources = value
                .as_object_mut()
                .and_then(|object| object.remove("source_files"));
            if !matches!(sources, Some(serde_json::Value::Object(_))) {
                return Err(invalid("admin permission directory source files required"));
            }
            Ok(value)
        };
        if payload(previous)? != payload(current)? {
            return Err(invalid("permission directory contents differ"));
        }
        let current = PermissionCatalog::parse(current)?;
        let previous_digest = format!("{:x}", Sha256::digest(previous.as_bytes()));
        if previous_digest == current.digest() {
            return Err(invalid("permission directory digest unchanged"));
        }
        Ok(Self {
            previous_digest,
            current,
        })
    }

    pub fn previous_digest(&self) -> &str {
        &self.previous_digest
    }
}

/// A reviewed controlled catalog transition between an exact archived predecessor and target
/// catalog with identical persisted DB authority (`permissions`, `builtin_roles`,
/// `platform_only_roots`, `retired_codes`), permitting only `source_files` changes and an exact
/// allowlisted route delta (empty for source-only rotations).
pub struct CatalogControlledTransition {
    previous_digest: String,
    pub(crate) current: PermissionCatalog,
}

impl CatalogControlledTransition {
    pub fn parse(
        previous: &str,
        current: &'static str,
        allowed_routes: &CatalogRouteDelta,
    ) -> Result<Self, IamCoreError> {
        let (prev_authority, prev_routes) = split_catalog_for_transition(previous)?;
        let (curr_authority, curr_routes) = split_catalog_for_transition(current)?;
        if prev_authority != curr_authority {
            return Err(invalid("permission directory authority differs"));
        }
        verify_allowlisted_route_delta(&prev_routes, &curr_routes, allowed_routes)?;
        let current = PermissionCatalog::parse(current)?;
        let previous_digest = format!("{:x}", Sha256::digest(previous.as_bytes()));
        if previous_digest == current.digest() {
            return Err(invalid("permission directory digest unchanged"));
        }
        Ok(Self {
            previous_digest,
            current,
        })
    }

    /// Exact inverse transition for controlled rollback from an applied catalog back to its
    /// archived predecessor under the swapped route allowlist.
    pub fn rollback(
        applied: &str,
        previous: &'static str,
        forward_routes: &CatalogRouteDelta,
    ) -> Result<Self, IamCoreError> {
        let inverse = CatalogRouteDelta {
            added: forward_routes.removed.clone(),
            removed: forward_routes.added.clone(),
        };
        Self::parse(applied, previous, &inverse)
    }

    pub fn previous_digest(&self) -> &str {
        &self.previous_digest
    }

    pub fn target_digest(&self) -> &str {
        self.current.digest()
    }
}

type RouteKey = (String, String);

fn split_catalog_for_transition(
    document: &str,
) -> Result<(serde_json::Value, Vec<CatalogRouteEntry>), IamCoreError> {
    let mut value: serde_json::Value = serde_json::from_str(document)
        .map_err(|_| invalid("invalid admin permission directory"))?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| invalid("invalid admin permission directory"))?;
    let sources = object.remove("source_files");
    if !matches!(sources, Some(serde_json::Value::Object(_))) {
        return Err(invalid("admin permission directory source files required"));
    }
    let raw_routes = object
        .remove("routes")
        .ok_or_else(|| invalid("admin permission directory routes required"))?;
    let parsed: Vec<CatalogRouteEntry> = serde_json::from_value(raw_routes)
        .map_err(|_| invalid("invalid admin permission directory routes"))?;
    let _ = index_unique_routes(&parsed)?;
    Ok((value, parsed))
}

fn index_unique_routes(
    entries: &[CatalogRouteEntry],
) -> Result<BTreeMap<RouteKey, CatalogRouteEntry>, IamCoreError> {
    let mut indexed = BTreeMap::new();
    for entry in entries {
        if entry.method.trim().is_empty() || entry.path.trim().is_empty() {
            return Err(invalid("invalid admin permission directory route key"));
        }
        let key = (entry.method.clone(), entry.path.clone());
        if indexed.insert(key, entry.clone()).is_some() {
            return Err(invalid("duplicate admin permission directory route"));
        }
    }
    Ok(indexed)
}

fn verify_allowlisted_route_delta(
    previous_list: &[CatalogRouteEntry],
    current_list: &[CatalogRouteEntry],
    allowed: &CatalogRouteDelta,
) -> Result<(), IamCoreError> {
    let previous = index_unique_routes(previous_list)?;
    let current = index_unique_routes(current_list)?;
    let allowed_added = index_unique_routes(&allowed.added)?;
    let allowed_removed = index_unique_routes(&allowed.removed)?;
    if allowed_added
        .keys()
        .any(|key| allowed_removed.contains_key(key))
    {
        return Err(invalid("overlapping route delta allowlist"));
    }
    let mut actual_added = BTreeMap::new();
    let mut actual_removed = BTreeMap::new();
    for (key, entry) in &current {
        match previous.get(key) {
            None => {
                actual_added.insert(key.clone(), entry.clone());
            }
            Some(prev_entry) if prev_entry != entry => {
                return Err(invalid("permission directory route mutated unexpectedly"));
            }
            Some(_) => {}
        }
    }
    for (key, entry) in &previous {
        if !current.contains_key(key) {
            actual_removed.insert(key.clone(), entry.clone());
        }
    }
    if actual_added != allowed_added || actual_removed != allowed_removed {
        return Err(invalid("permission directory route delta not allowlisted"));
    }
    // Preserve exact retained route ordering (and exact full-array equality when allowlist is empty).
    let retained_prev: Vec<&CatalogRouteEntry> = previous_list
        .iter()
        .filter(|entry| !allowed_removed.contains_key(&(entry.method.clone(), entry.path.clone())))
        .collect();
    let retained_curr: Vec<&CatalogRouteEntry> = current_list
        .iter()
        .filter(|entry| !allowed_added.contains_key(&(entry.method.clone(), entry.path.clone())))
        .collect();
    if retained_prev != retained_curr {
        return Err(invalid("permission directory route order mutated"));
    }
    Ok(())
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
    fn metadata_rotation_accepts_source_changes_only() {
        let mut old: serde_json::Value =
            serde_json::from_str(document(&["a"], &["a"], &[])).unwrap();
        old["source_files"] = serde_json::json!({"employee.openapi.json": "old"});
        let previous = old.to_string();
        old["source_files"]["employee.openapi.json"] = serde_json::json!("new");
        let current = Box::leak(old.to_string().into_boxed_str());
        assert!(CatalogMetadataRotation::parse(&previous, current).is_ok());
        old["permissions"][0]["platform_only"] = serde_json::json!(true);
        let changed = Box::leak(old.to_string().into_boxed_str());
        assert!(CatalogMetadataRotation::parse(&previous, changed).is_err());
        assert!(CatalogMetadataRotation::parse(current, current).is_err());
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

    fn route_entry(method: &str, path: &str, permission: &str, write: bool) -> CatalogRouteEntry {
        CatalogRouteEntry {
            method: method.into(),
            path: path.into(),
            permission: permission.into(),
            platform_only: false,
            rpc: format!("/example.v1.Service/{method}"),
            surface: "gateway".into(),
            write,
        }
    }

    fn full_doc(
        source_sha: &str,
        routes: &[CatalogRouteEntry],
        perms: &[(&str, bool, bool)],
    ) -> serde_json::Value {
        serde_json::json!({
            "schema": "flare.admin.permissions/v1",
            "version": 1,
            "source_files": { "employee.openapi.json": source_sha },
            "permissions": perms.iter().map(|(code, ro, po)| serde_json::json!({
                "code": code, "read_only": ro, "platform_only": po
            })).collect::<Vec<_>>(),
            "routes": routes,
            "builtin_roles": [{
                "key": "platform_admin", "name": "Admin", "scope_type": "platform",
                "restrict_to_pool": false, "allow": [{"kind": "read"}], "deny": []
            }],
            "retired_codes": [],
            "platform_only_roots": ["platform"]
        })
    }

    #[test]
    fn controlled_transition_enforces_exact_source_and_allowlisted_route_deltas_and_rollback() {
        let perms = &[("a:read", true, false), ("a:write", false, false)];
        let keep = route_entry("GET", "/admin/v1/items", "a:read", false);
        let removed = route_entry("PATCH", "/admin/v1/legacy", "a:write", true);
        let added_1 = route_entry("GET", "/admin/v1/v2/a", "a:read", false);
        let added_2 = route_entry("PUT", "/admin/v1/v2/b", "a:write", true);

        let pred_a = full_doc("sha-old", &[keep.clone(), removed.clone()], perms).to_string();
        let pred_b = full_doc("sha-mid", &[keep.clone(), removed.clone()], perms).to_string();
        let target: &'static str = Box::leak(
            full_doc(
                "sha-new",
                &[keep.clone(), added_1.clone(), added_2.clone()],
                perms,
            )
            .to_string()
            .into_boxed_str(),
        );

        // Source-only transition succeeds with empty route allowlist.
        let pred_b_static: &'static str = Box::leak(pred_b.clone().into_boxed_str());
        let source_only = CatalogControlledTransition::parse(
            &pred_a,
            pred_b_static,
            &CatalogRouteDelta::default(),
        )
        .unwrap();
        assert_ne!(source_only.previous_digest(), source_only.target_digest());

        // Route + source transition fails with empty allowlist, succeeds with exact allowlist for both predecessors.
        assert!(
            CatalogControlledTransition::parse(&pred_a, target, &CatalogRouteDelta::default())
                .is_err()
        );
        let delta = CatalogRouteDelta {
            added: vec![added_1.clone(), added_2.clone()],
            removed: vec![removed.clone()],
        };
        let from_a = CatalogControlledTransition::parse(&pred_a, target, &delta).unwrap();
        let from_b = CatalogControlledTransition::parse(&pred_b, target, &delta).unwrap();
        assert_eq!(from_a.target_digest(), from_b.target_digest());
        assert_ne!(from_a.previous_digest(), from_b.previous_digest());

        // Controlled rollback reverses the exact allowlist back to predecessor A.
        let pred_a_static: &'static str = Box::leak(pred_a.clone().into_boxed_str());
        let rb = CatalogControlledTransition::rollback(target, pred_a_static, &delta).unwrap();
        assert_eq!(rb.previous_digest(), from_a.target_digest());
        assert_eq!(rb.target_digest(), from_a.previous_digest());

        // Any permission, built-in role, or unallowlisted route mutation fails closed.
        let mut bad_perm = full_doc(
            "sha-new",
            &[keep.clone(), added_1.clone(), added_2.clone()],
            perms,
        );
        bad_perm["permissions"][0]["platform_only"] = serde_json::json!(true);
        let bad_perm_s: &'static str = Box::leak(bad_perm.to_string().into_boxed_str());
        assert!(CatalogControlledTransition::parse(&pred_a, bad_perm_s, &delta).is_err());

        let mut bad_role = full_doc(
            "sha-new",
            &[keep.clone(), added_1.clone(), added_2.clone()],
            perms,
        );
        bad_role["builtin_roles"][0]["allow"] = serde_json::json!([]);
        let bad_role_s: &'static str = Box::leak(bad_role.to_string().into_boxed_str());
        assert!(CatalogControlledTransition::parse(&pred_a, bad_role_s, &delta).is_err());

        let extra = route_entry("DELETE", "/admin/v1/v2/rogue", "a:write", true);
        let bad_routes_s: &'static str = Box::leak(
            full_doc(
                "sha-new",
                &[keep.clone(), added_1.clone(), added_2.clone(), extra],
                perms,
            )
            .to_string()
            .into_boxed_str(),
        );
        assert!(CatalogControlledTransition::parse(&pred_a, bad_routes_s, &delta).is_err());
        assert!(
            CatalogControlledTransition::parse(target, target, &CatalogRouteDelta::default())
                .is_err()
        );

        // Unknown route field fails closed even when all 7 known fields match.
        let mut extra_field = full_doc("sha-new", &[keep, added_1, added_2], perms);
        extra_field["routes"][0]["unknown_ext"] = serde_json::json!(true);
        let extra_field_s: &'static str = Box::leak(extra_field.to_string().into_boxed_str());
        assert!(CatalogControlledTransition::parse(&pred_a, extra_field_s, &delta).is_err());

        // Reordered retained routes fail closed even when source-only or exact route delta matches.
        let keep_a = route_entry("GET", "/admin/v1/items", "a:read", false);
        let keep_b = route_entry("GET", "/admin/v1/other", "a:read", false);
        let ordered_prev = full_doc("sha-1", &[keep_a.clone(), keep_b.clone()], perms).to_string();
        let reordered_curr: &'static str = Box::leak(
            full_doc("sha-2", &[keep_b, keep_a], perms)
                .to_string()
                .into_boxed_str(),
        );
        assert!(
            CatalogControlledTransition::parse(
                &ordered_prev,
                reordered_curr,
                &CatalogRouteDelta::default()
            )
            .is_err()
        );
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
