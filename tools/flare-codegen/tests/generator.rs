//! Plans run against this template's own shared files, so a moved registration anchor fails here.
use flare_codegen::{
    Result,
    application::{
        WorkspaceReadModel, WorkspaceSnapshot, commands::CommandHandler, queries::QueryHandler,
    },
    domain::{Field, FieldType, ModuleSpec},
    infrastructure::Workspace,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

fn template() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn spec() -> ModuleSpec {
    ModuleSpec {
        name: "test-asset".into(),
        resource: "test-assets".into(),
        title: "资产管理".into(),
        title_i18n: BTreeMap::new(),
        fields: Vec::new(),
    }
}
fn field(name: &str, kind: FieldType) -> Field {
    Field {
        name: name.into(),
        label: name.into(),
        label_i18n: BTreeMap::new(),
        kind,
        max_length: None,
    }
}
#[derive(Clone)]
struct Memory(WorkspaceSnapshot);
impl WorkspaceReadModel for Memory {
    fn snapshot(&self) -> Result<WorkspaceSnapshot> {
        Ok(self.0.clone())
    }
}
fn memory() -> Memory {
    Memory(Workspace::new(template()).unwrap().snapshot().unwrap())
}
fn preview(spec: &ModuleSpec) -> BTreeMap<String, String> {
    QueryHandler(memory())
        .preview(spec)
        .unwrap()
        .files()
        .clone()
}
fn refused(spec: &ModuleSpec) -> String {
    QueryHandler(memory()).preview(spec).unwrap_err().0
}

#[test]
fn registers_the_context_in_every_shared_file() {
    let files = preview(&spec());
    for path in [
        "modules/flare-admin-test-asset/src/api.rs",
        "modules/flare-admin-test-asset/resources/schema.sql",
        "modules/flare-admin-test-asset/src/interface.rs",
        "contracts/management/fragments/test-asset.json",
        "frontend/admin/src/api/test-asset.ts",
        "frontend/admin/src/viewmodels/test-asset/useTestAssets.ts",
        "frontend/admin/src/views/TestAssetView.vue",
        "frontend/admin/tests/viewmodels/test-test-asset.mjs",
        ".flare/modules/test-asset.json",
    ] {
        assert!(files.contains_key(path), "{path}");
    }
    assert!(
        !files
            .keys()
            .any(|p| p.starts_with("migrations/") || p.contains("src/modules"))
    );
    let has = |path: &str, text: &str| {
        assert!(files[path].contains(text), "{path} lacks {text}");
    };
    has("Cargo.toml", "\"modules/flare-admin-test-asset\",\n]");
    has(
        "server/Cargo.toml",
        "flare-admin-test-asset = { path = \"../modules/flare-admin-test-asset\" }",
    );
    assert!(!files.contains_key("server/src/interface/http/mod.rs"));
    has(
        "modules/flare-admin-test-asset/src/lib.rs",
        "pub mod interface;",
    );
    has(
        "modules/flare-admin-test-asset/src/api.rs",
        "pub use crate::interface::routes;",
    );
    has(
        "scripts/test-pg.py",
        "    yield \"test_asset_pg\", runtime_context(\"cr\"), [\"-p\", \"flare-admin-test-asset\", \"--test\", \"test_asset_pg\"]\n    # flare-codegen registers",
    );
    has(
        "modules/flare-admin-test-asset/tests/test_asset_pg.rs",
        "#[ignore = \"requires the disposable context database from scripts/test-pg.py\"]",
    );
    has(
        "modules/flare-admin-test-asset/src/interface.rs",
        "DELETE \"/api/v1/admin/system/test-assets/{id}\" => crate::interface::delete::<S>, Command, Permission(\"admin:test-assets:delete\"), [];",
    );
    has(
        "server/src/interface/http/routes.rs",
        "flare_admin_asset::api::routes(),\n        flare_admin_test_asset::api::routes(),\n    ]",
    );
    let schema = &files["server/src/bootstrap/initial/schema.rs"];
    let count: usize = schema
        .split("pub const SCHEMAS: [&str; ")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .unwrap()
        .parse()
        .unwrap();
    let listed = schema
        .split("pub const SCHEMAS")
        .nth(1)
        .unwrap()
        .split("];")
        .next()
        .unwrap()
        .matches("::api::SCHEMA")
        .count();
    assert_eq!(count, listed);
    has(
        "server/src/bootstrap/initial/schema.rs",
        "    flare_admin_test_asset::api::SCHEMA,\n];",
    );
    has(
        "server/src/bootstrap/initial/schema.rs",
        "\"platform_notices\",\n                \"platform_test_asset\"",
    );
    for path in [
        "server/resources/db-roles.sql",
        "server/src/bootstrap/initial/db_roles.rs",
    ] {
        has(path, ", 'platform_test_asset_owner'];");
    }
    has(
        "server/src/bootstrap/initial/db_roles.rs",
        "\"platform_test_asset_owner\",",
    );
    has(
        "server/src/bootstrap/wire/pools.rs",
        ",'platform_test_asset'])",
    );
    has(
        "server/src/bootstrap/wire/pools.rs",
        ",'platform_test_asset_owner'])",
    );
    has(
        "server/src/bootstrap/wire/pools.rs",
        "            \"platform_test_asset_owner\",\n        ] {",
    );
    has(
        "frontend/admin/src/router/menu.ts",
        "permission: PERMISSIONS.ADMIN_TEST_ASSETS,",
    );
    has(
        "frontend/admin/src/i18n/index.ts",
        "  'test-assets': 'test-asset.title',\n",
    );
    for locale in ["zh-CN", "en-US"] {
        let path = format!("frontend/admin/src/i18n/locales/{locale}.json");
        let catalog: BTreeMap<String, String> = serde_json::from_str(&files[&path]).unwrap();
        assert_eq!(catalog["test-asset.title"], "资产管理");
        assert!(catalog.contains_key("permission.admin.test-assets.delete"));
    }
    let manifest: serde_json::Value =
        serde_json::from_str(&files[".flare/modules/test-asset.json"]).unwrap();
    assert_eq!(manifest["generator_version"], 2);
    assert!(manifest.get("migration").is_none() && manifest.get("grant_admin").is_none());
}

#[test]
fn schema_has_per_context_owner_grants_and_no_cross_schema_keys() {
    let sql = &preview(&spec())["modules/flare-admin-test-asset/resources/schema.sql"];
    for line in [
        "CREATE SCHEMA platform_test_asset;",
        "ALTER SCHEMA platform_test_asset OWNER TO platform_test_asset_owner;",
        "CREATE TABLE platform_test_asset.test_assets (",
        "CONSTRAINT uq_test_assets_tenant_id_code UNIQUE (tenant_id, code)",
        "GRANT SELECT,INSERT,UPDATE,DELETE ON platform_test_asset.test_assets TO platform_api,platform_worker;",
        "GRANT SELECT ON platform_test_asset.test_assets TO platform_reader;",
    ] {
        assert!(sql.contains(line), "{line}");
    }
    assert!(!sql.contains("REFERENCES") && !sql.contains("flare_"));
}

#[test]
fn rejects_injection_and_reserved_fields() {
    for name in [
        "../escape",
        "type",
        "x;drop",
        "Upper",
        "input",
        "postgres",
        "tenant-id",
        "command-handler",
    ] {
        let mut s = spec();
        s.name = name.into();
        assert!(s.validate().is_err());
    }
    for name in ["tenant_id", "select", "field/name"] {
        let mut s = spec();
        s.fields.push(field(name, FieldType::String));
        assert!(s.validate().is_err());
    }
    let mut s = spec();
    s.resource = "a".repeat(39);
    assert!(
        s.validate().is_err(),
        "derived index names must fit 63 bytes"
    );
    assert!(
        serde_json::from_str::<ModuleSpec>(
            r#"{"name":"valid","resource":"valids","title":"test","shell":"execute"}"#
        )
        .is_err()
    );
}
#[test]
fn rejects_duplicate_fields_and_invalid_lengths() {
    let mut s = spec();
    let mut notes = field("notes", FieldType::String);
    notes.max_length = Some(20);
    s.fields = vec![notes.clone(), notes];
    assert!(s.validate().is_err());
    s.fields.pop();
    s.fields[0].max_length = Some(0);
    assert!(s.validate().is_err());
    s.fields[0].max_length = Some(20);
    s.fields[0].kind = FieldType::Boolean;
    assert!(s.validate().is_err());
}
#[test]
fn escapes_labels_in_code() {
    let mut s = spec();
    s.title = "</script>'资产".into();
    s.title_i18n.insert("en-US".into(), "</script>'x".into());
    let files = preview(&s);
    for (path, text) in &files {
        if !path.ends_with(".json") {
            assert!(!text.contains("</script>'"), "{path}");
        }
    }
    let catalog: BTreeMap<String, String> =
        serde_json::from_str(&files["frontend/admin/src/i18n/locales/zh-CN.json"]).unwrap();
    assert_eq!(catalog["test-asset.title"], s.title);
}
#[test]
fn rejects_conflicts_with_existing_modules() {
    let mut s = spec();
    s.name = "asset".into();
    assert!(refused(&s).contains("Module already exists"));
    // A platform crate in crates/ holds its name too.
    let mut s = spec();
    s.name = "dictionary".into();
    assert!(refused(&s).contains("Module already exists"));
    let mut s = spec();
    s.resource = "assets".into();
    assert!(refused(&s).contains("API resource"));
    let mut s = spec();
    s.resource = "rbac".into();
    assert!(refused(&s).contains("Permission admin:rbac"));
    let mut s = spec();
    s.name = "file".into();
    assert!(refused(&s).contains("Message namespace file"));
    let mut s = spec();
    s.resource = "login".into();
    assert!(refused(&s).contains("Frontend route login"));
}
#[test]
fn rejects_permission_constant_collisions() {
    let mut m = memory();
    let catalog = "contracts/admin/permissions.catalog.json";
    let text = m.0.sources[catalog].replace("\"admin:assets:create\"", "\"admin:jobs:run\"");
    m.0.sources.insert(catalog.into(), text);
    let mut s = spec();
    s.resource = "jobs-run".into();
    let error = QueryHandler(m).preview(&s).unwrap_err().0;
    assert!(
        error.contains("ADMIN_JOBS_RUN") && error.contains("admin:jobs:run"),
        "{error}"
    );
}
#[test]
fn missing_anchor_fails_the_whole_plan() {
    let mut m = memory();
    let routes = "server/src/interface/http/routes.rs";
    let text = m.0.sources[routes].replace("flare-codegen appends", "appends");
    m.0.sources.insert(routes.into(), text);
    let error = QueryHandler(m).preview(&spec()).unwrap_err().0;
    assert!(
        error.contains(routes) && error.contains("anchor"),
        "{error}"
    );
}
#[test]
fn preserves_types_and_optimistic_tenant_checks() {
    let mut s = spec();
    for (name, kind) in [
        ("notes", FieldType::String),
        ("amount", FieldType::Integer),
        ("enabled", FieldType::Boolean),
    ] {
        s.fields.push(field(name, kind));
    }
    let files = preview(&s);
    let domain = &files["modules/flare-admin-test-asset/src/domain.rs"];
    for declaration in ["pub notes: String", "pub amount: i32", "pub enabled: bool"] {
        assert!(domain.contains(declaration));
    }
    let sql = &files["modules/flare-admin-test-asset/src/infrastructure.rs"];
    assert!(sql.contains("WHERE tenant_id=$1 AND id=$2 AND revision=$3"));
    assert!(sql.contains("platform_test_asset.test_assets"));
    assert!(!sql.contains("SELECT *") && !sql.contains("Transaction"));
    let view = &files["frontend/admin/src/views/TestAssetView.vue"];
    assert!(view.contains("NInputNumber") && view.contains("NSwitch"));
    assert!(!view.contains("@/api") && !view.contains("admin:test-assets"));
    let plain = preview(&spec());
    let view = &plain["frontend/admin/src/views/TestAssetView.vue"];
    assert!(!view.contains("NInputNumber") && !view.contains("NSwitch"));
}
#[test]
fn generates_localized_labels() {
    let mut s = spec();
    s.title_i18n.insert("en-US".into(), "Test assets".into());
    let mut notes = field("notes", FieldType::String);
    notes.label = "备注".into();
    notes.label_i18n.insert("en".into(), "Notes".into());
    s.fields.push(notes);
    let files = preview(&s);
    let english: BTreeMap<String, String> =
        serde_json::from_str(&files["frontend/admin/src/i18n/locales/en-US.json"]).unwrap();
    assert_eq!(english["test-asset.title"], "Test assets");
    assert_eq!(english["test-asset.field.notes"], "Notes");
    assert_eq!(english["permission.admin.test-assets.create"], "Add");
    let chinese: BTreeMap<String, String> =
        serde_json::from_str(&files["frontend/admin/src/i18n/locales/zh-CN.json"]).unwrap();
    assert_eq!(chinese["test-asset.field.notes"], "备注");
    assert!(files["frontend/admin/src/views/TestAssetView.vue"].contains("test-asset.field.notes"));
    assert!(files["frontend/admin/src/router/menu.ts"].contains("label: \"Test assets\""));
    s.title_i18n.insert("bad/tag".into(), "Invalid".into());
    assert!(s.validate().is_err());
}

static NEXT: AtomicU64 = AtomicU64::new(0);
/// A scratch project holding copies of the files the generator reads.
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "flare-codegen-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        for (name, text) in memory().0.sources {
            let p = path.join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        Self(path)
    }
    fn workspace(&self) -> Workspace {
        Workspace::new(&self.0).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn writes_the_plan_and_then_refuses_a_second_run() {
    let f = Fixture::new();
    let workspace = f.workspace();
    let plan = QueryHandler(workspace.clone()).preview(&spec()).unwrap();
    CommandHandler(workspace.clone()).generate(plan).unwrap();
    assert!(
        f.0.join("modules/flare-admin-test-asset/resources/schema.sql")
            .is_file()
    );
    let routes = fs::read_to_string(f.0.join("server/src/interface/http/routes.rs")).unwrap();
    assert!(routes.contains("flare_admin_test_asset::api::routes()"));
    assert!(
        QueryHandler(workspace)
            .preview(&spec())
            .unwrap_err()
            .0
            .contains("Module already exists")
    );
}
#[test]
fn preview_is_read_only_and_stale_plan_cannot_write() {
    let f = Fixture::new();
    let workspace = f.workspace();
    let before = workspace.snapshot().unwrap();
    let plan = QueryHandler(workspace.clone()).preview(&spec()).unwrap();
    assert_eq!(workspace.snapshot().unwrap(), before);
    let routes = f.0.join("server/src/interface/http/routes.rs");
    fs::write(&routes, "user changes").unwrap();
    assert!(CommandHandler(workspace).generate(plan).is_err());
    assert_eq!(fs::read_to_string(routes).unwrap(), "user changes");
    assert!(!f.0.join("modules/flare-admin-test-asset").exists());
}
#[cfg(unix)]
#[test]
fn symlink_output_is_rejected() {
    let f = Fixture::new();
    let outside = Fixture::new();
    fs::rename(f.0.join("modules"), f.0.join("modules-real")).unwrap();
    std::os::unix::fs::symlink(&outside.0, f.0.join("modules")).unwrap();
    let workspace = f.workspace();
    let plan = QueryHandler(workspace.clone()).preview(&spec()).unwrap();
    let cargo = fs::read_to_string(f.0.join("Cargo.toml")).unwrap();
    assert!(CommandHandler(workspace).generate(plan).is_err());
    assert!(!outside.0.join("flare-admin-test-asset").exists());
    assert_eq!(fs::read_to_string(f.0.join("Cargo.toml")).unwrap(), cargo);
}
#[cfg(unix)]
#[test]
fn failed_write_restores_every_shared_file() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let workspace = f.workspace();
    let before = workspace.snapshot().unwrap();
    let plan = QueryHandler(workspace.clone()).preview(&spec()).unwrap();
    // Cargo.toml and the frontend files sort before routes.rs, so they are already written.
    let routes = f.0.join("server/src/interface/http/routes.rs");
    fs::set_permissions(&routes, fs::Permissions::from_mode(0o444)).unwrap();
    let error = CommandHandler(workspace.clone())
        .generate(plan)
        .unwrap_err()
        .0;
    fs::set_permissions(&routes, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(!error.contains("rollback"), "{error}");
    assert_eq!(workspace.snapshot().unwrap(), before);
}
