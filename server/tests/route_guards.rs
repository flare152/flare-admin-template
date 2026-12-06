//! Guards on the route table (layout §3 C3, C8, C16). They read the table, the reviewed Management
//! contract and nothing else: no database, no server.
use flare_admin::{AppState, interface::http::routes::routes};
use flare_admin_http::{Access, Kind, Route};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn contract() -> Value {
    serde_json::from_str(include_str!(
        "../../contracts/management/management-v1.openapi.json"
    ))
    .unwrap()
}

/// Route and contract paths are the same server paths; `/api/v1/admin/x/{id}` compares as `/x/{}`.
fn shape(path: &str) -> String {
    let path = &path.replace(':', "/");
    let public = path
        .strip_prefix("/api/v1")
        .filter(|rest| rest.starts_with("/public/"));
    let path = path
        .strip_prefix("/api/v1/admin")
        .or(public)
        .unwrap_or(path);
    path.split('/')
        .map(|segment| {
            if segment.starts_with('{') {
                "{}"
            } else {
                segment
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Platform operations of the contract: (METHOD, shape) → operation.
fn platform_operations(document: &Value) -> BTreeMap<(String, String), Value> {
    let mut operations = BTreeMap::new();
    for (path, methods) in document["paths"].as_object().unwrap() {
        for (method, operation) in methods.as_object().unwrap() {
            if operation["x-surface"] == "platform" {
                operations.insert((method.to_uppercase(), shape(path)), operation.clone());
            }
        }
    }
    operations
}

/// Management routes the browser reaches: everything under `/api/v1/`.
fn management_routes() -> impl Iterator<Item = Route<AppState>> {
    routes()
        .into_iter()
        .filter(|route| route.path.starts_with("/api/v1/"))
}

#[test]
fn route_table_permissions_and_openapi_agree() {
    let operations = platform_operations(&contract());
    let mut routed = BTreeSet::new();
    for route in management_routes() {
        let key = (route.method.to_owned(), shape(route.path));
        let operation = operations
            .get(&key)
            .unwrap_or_else(|| panic!("{} {} is not in the contract", route.method, route.path));
        let expected = match route.access {
            Access::Permission(code) => Value::from(code),
            Access::Session | Access::Anonymous => Value::Null,
        };
        assert_eq!(
            operation["x-permission"], expected,
            "{} {}: route table and contract name different permissions",
            route.method, route.path
        );
        routed.insert(key);
    }
    for key in operations.keys() {
        assert!(
            routed.contains(key) || key.1.ends_with("/auth/introspect"),
            "{} {} is in the contract but not in the route table",
            key.0,
            key.1
        );
    }
}

#[test]
fn get_and_head_routes_are_queries() {
    for route in routes() {
        let reads = matches!(route.method, "GET" | "HEAD");
        assert_eq!(
            reads,
            route.kind == Kind::Query,
            "{} {}: GET/HEAD routes are queries and only they are",
            route.method,
            route.path
        );
    }
}

#[test]
fn idempotency_key_routes_pass_the_idempotency_store() {
    let operations = platform_operations(&contract());
    for route in management_routes() {
        let operation = &operations[&(route.method.to_owned(), shape(route.path))];
        let requires_key = operation["parameters"]
            .as_array()
            .is_some_and(|parameters| {
                parameters.iter().any(|parameter| {
                    parameter["in"] == "header"
                        && parameter["name"]
                            .as_str()
                            .is_some_and(|name| name.eq_ignore_ascii_case("idempotency-key"))
                })
            });
        if route.idempotent() {
            assert!(
                requires_key,
                "{} {}: an Idempotent route declares Idempotency-Key in the contract",
                route.method, route.path
            );
            assert_eq!(route.kind, Kind::Command, "{} {}", route.method, route.path);
        } else if requires_key {
            // Commands whose response must not be replayed (a one-time secret) or that commit
            // the key with their effects deduplicate in the handler instead of the shared store.
            assert_eq!(route.kind, Kind::Command, "{} {}", route.method, route.path);
            assert!(
                handler_source(&route)
                    .to_ascii_lowercase()
                    .contains("\"idempotency-key\""),
                "{} {}: takes Idempotency-Key but is not Idempotent and its handler never reads it",
                route.method,
                route.path
            );
        }
    }
}

/// The source of the module that holds `route`'s handler, found through its row in a route
/// table: the IAM table of `flare-admin-http`, the platform table of `flare-admin-web` or a
/// business module's `src/interface.rs`.
fn handler_source(route: &Route<AppState>) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut tables = vec![
        ("crates/flare-admin-http".to_owned(), "src/iam/mod.rs"),
        ("crates/flare-admin-web".to_owned(), "src/routes.rs"),
    ];
    for module in std::fs::read_dir(root.join("modules")).unwrap().flatten() {
        let name = module.file_name().to_string_lossy().into_owned();
        tables.push((format!("modules/{name}"), "src/interface.rs"));
    }
    let row = format!("{} \"{}\" => crate::", route.method, route.path);
    let (crate_dir, table) = tables
        .into_iter()
        .filter_map(|(dir, file)| {
            let table = std::fs::read_to_string(root.join(&dir).join(file)).ok()?;
            Some((dir, table))
        })
        .find(|(_, table)| table.contains(&row))
        .expect("route row");
    let start = table.find(&row).expect("route row") + row.len();
    let handler = &table[start..start + table[start..].find(',').expect("handler")];
    let handler = handler.trim_end_matches("::<S>");
    let module = &handler[..handler.rfind("::").expect("handler module")];
    let base = root
        .join(crate_dir)
        .join("src")
        .join(module.replace("::", "/"));
    std::fs::read_to_string(base.with_extension("rs"))
        .or_else(|_| std::fs::read_to_string(base.join("mod.rs")))
        .unwrap_or_else(|_| panic!("no source for {handler}"))
}
