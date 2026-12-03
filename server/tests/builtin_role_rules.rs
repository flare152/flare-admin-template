//! Executed equivalence against the existing policy, not a copied expected matcher.
use flare_admin::bootstrap::wire::iam::{PERMISSION_CATALOG, host};
use flare_admin_iam::api::PermissionFacts;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn builtin_platform_admin_covers_catalog_without_near_miss_expansion() {
    let document: serde_json::Value = serde_json::from_str(PERMISSION_CATALOG).unwrap();
    let mut universe: BTreeMap<String, PermissionFacts> = document["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["code"].as_str().unwrap().to_string(),
                PermissionFacts::default(),
            )
        })
        .collect();
    // Menu groups, unknown-but-persisted future codes, boundary near misses, casing
    // and the historical settings prefix are part of the equivalence obligation.
    for root in [
        "im",
        "platform",
        "core",
        "admin:system",
        "admin:overview",
        "admin:logs",
        "admin:jobs",
        "admin:settings",
        "admin:rbac",
        "admin:rbac:tenants",
        "admin:rbac:permissions",
        "admin:rbac:employees",
        "admin:rbac:roles",
        "admin:files",
    ] {
        for code in [
            root.to_string(),
            format!("{root}:future"),
            format!("{root}-extra"),
            format!("{root}Extra"),
            root.to_uppercase(),
            format!(" {root} "),
        ] {
            universe.insert(code, PermissionFacts::default());
        }
    }
    let host = host().unwrap();
    let actual = host
        .catalog
        .builtin_roles()
        .select("platform_admin", &universe, &BTreeSet::new())
        .unwrap();
    for permission in document["permissions"].as_array().unwrap() {
        let code = permission["code"].as_str().unwrap();
        if code.starts_with("catalog:") {
            assert!(actual.contains(code));
        }
    }
    for code in [
        "catalog-extra:read",
        " catalog:tenants:read ",
        "CATALOG:tenants:read",
    ] {
        assert!(!actual.contains(code));
    }
}

#[test]
fn builtin_role_matrix_keeps_sensitive_writes_and_tenant_scope_separate() {
    let host = host().unwrap();
    let roles = host.catalog.builtin_roles();
    let document: serde_json::Value = serde_json::from_str(PERMISSION_CATALOG).unwrap();
    let universe: BTreeMap<String, PermissionFacts> = document["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["code"].as_str().unwrap().to_string(),
                PermissionFacts {
                    read_only: p["read_only"].as_bool(),
                    platform_only: p["platform_only"].as_bool().unwrap(),
                },
            )
        })
        .collect();
    let pool: BTreeSet<_> = universe.keys().cloned().collect();
    let select = |key| roles.select(key, &universe, &pool).unwrap();
    assert_eq!(roles.rules().count(), 6);
    for role in roles.rules() {
        if role.scope_type == flare_admin_iam::api::ScopeType::Tenant {
            assert!(!select(&role.key).contains("catalog:tenants:create"));
        }
    }
    for (key, allowed, denied) in [
        (
            "platform_auditor",
            "admin:logs",
            "admin:rbac:employees:create",
        ),
        (
            "security_officer",
            "admin:rbac:employees:create",
            "admin:settings:update",
        ),
        (
            "viewer",
            "admin:rbac:employees",
            "admin:rbac:employees:create",
        ),
    ] {
        let grant = select(key);
        assert!(grant.contains(allowed), "{key}: required code missing");
        assert!(!grant.contains(denied), "{key}: unexpected authority");
    }
    assert!(select("platform_admin").contains("catalog:tenants:create"));
    for key in ["tenant_owner", "tenant_admin", "viewer"] {
        assert!(
            select(key)
                .iter()
                .all(|c| pool.contains(c) && !universe[c].platform_only)
        );
        assert!(
            roles
                .select(key, &universe, &BTreeSet::new())
                .unwrap()
                .is_empty()
        );
    }
}
