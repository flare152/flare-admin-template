//! Executable route snapshots, consumed by the code-owned permission directory.
use flare_admin::interface::http::routes::{self, Access, Kind};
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
    let rows: Vec<_> = routes::ROUTES
        .iter()
        .filter(|route| route.guarded() && route.access != Access::Anonymous)
        .map(|route| {
            let path = route.path.trim_start_matches("/api/v1/admin");
            let path: Vec<_> = path
                .split('/')
                .map(|segment| {
                    if segment.starts_with('{') {
                        "*"
                    } else {
                        segment
                    }
                })
                .collect();
            let (permission, bypass) = match route.access {
                Access::Permission(code) => (Some(code), false),
                _ => (None, true),
            };
            json!({
                "method":route.method,"path":path.join("/"),
                "permission":permission,"bypass":bypass,"public":false,
                "query":route.kind == Kind::Query,"idempotent":route.idempotent(),
                "write":route.kind == Kind::Command,
                "reason_required":route.requires_audit_reason(),
                "platform_only":false,
            })
        })
        .collect();
    snapshot(
        "platform-routes.json",
        json!({
            "schema":"flare.admin.routes/v1","surface":"platform","routes":rows,
            "source_files":{
                "server/src/interface/http/routes.rs":format!("{:x}",Sha256::digest(include_bytes!("../src/interface/http/routes.rs"))),
                "server/src/lib.rs":format!("{:x}",Sha256::digest(include_bytes!("../src/lib.rs"))),
            },
            "platform_only_permission_roots":flare_admin::PLATFORM_ONLY_PERMISSION_CODES,
            "iam_platform_only_roots":["admin:rbac:tenants","admin:rbac:permissions","admin:rbac:assignments"],
        }),
    );
}
