//! Executable route snapshots, consumed by the code-owned permission directory.
use flare_admin::interface::http::routes;
use flare_admin_http::route_catalog;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;

fn snapshot(name: &str, value: Value) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../contracts/admin/fragments")
        .join(name);
    let mut bytes = serde_json::to_vec_pretty(&value).unwrap();
    bytes.push(b'\n');
    if std::env::var("FLARE_UPDATE_SNAPSHOTS").as_deref() == Ok("1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &bytes).unwrap();
    }
    assert!(
        std::fs::read(path).unwrap() == bytes,
        "route catalog drift: {name}"
    );
}

#[test]
fn platform_route_catalog() {
    // One row per guarded route that names who may call it; the path keeps the catalog's
    // `*` form relative to `/api/v1/admin`.
    let rows = route_catalog(&routes::routes());
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut sources = serde_json::Map::new();
    for table in route_tables(&root) {
        let name = table
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let digest = format!("{:x}", Sha256::digest(std::fs::read(&table).unwrap()));
        sources.insert(name, json!(digest));
    }
    snapshot(
        "platform-routes.json",
        json!({
            "schema":"flare.admin.routes/v1","surface":"platform","routes":rows,
            "source_files":sources,
            "platform_only_permission_roots":flare_admin::PLATFORM_ONLY_PERMISSION_CODES,
            "iam_platform_only_roots":["admin:rbac:tenants","admin:rbac:permissions","admin:rbac:assignments"],
        }),
    );
}

/// Every file that declares route rows or mounts them: the IAM and platform tables, the router,
/// the host's table and `lib.rs`, and each business module's `src/interface.rs`.
fn route_tables(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut tables: Vec<_> = [
        "crates/flare-admin-http/src/iam/mod.rs",
        "crates/flare-admin-http/src/route.rs",
        "crates/flare-admin-web/src/routes.rs",
        "server/src/interface/http/routes.rs",
        "server/src/lib.rs",
    ]
    .into_iter()
    .map(|path| root.join(path))
    .collect();
    for module in std::fs::read_dir(root.join("modules")).unwrap().flatten() {
        let table = module.path().join("src/interface.rs");
        if table.is_file() {
            tables.push(table);
        }
    }
    tables.sort();
    tables
}
