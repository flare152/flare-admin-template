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
    snapshot(
        "platform-routes.json",
        json!({
            "schema":"flare.admin.routes/v1","surface":"platform","routes":rows,
            "source_files":{
                "crates/flare-admin-http/src/iam/mod.rs":format!("{:x}",Sha256::digest(include_bytes!("../../crates/flare-admin-http/src/iam/mod.rs"))),
                "crates/flare-admin-http/src/route.rs":format!("{:x}",Sha256::digest(include_bytes!("../../crates/flare-admin-http/src/route.rs"))),
                "server/src/interface/http/routes.rs":format!("{:x}",Sha256::digest(include_bytes!("../src/interface/http/routes.rs"))),
                "server/src/lib.rs":format!("{:x}",Sha256::digest(include_bytes!("../src/lib.rs"))),
            },
            "platform_only_permission_roots":flare_admin::PLATFORM_ONLY_PERMISSION_CODES,
            "iam_platform_only_roots":["admin:rbac:tenants","admin:rbac:permissions","admin:rbac:assignments"],
        }),
    );
}
