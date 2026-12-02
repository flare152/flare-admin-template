use flare_codegen::{
    Result,
    application::{
        WorkspaceReadModel, WorkspaceSnapshot, commands::CommandHandler, queries::QueryHandler,
    },
    domain::{Field, FieldType, ModuleSpec},
    infrastructure::Workspace,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
fn spec() -> ModuleSpec {
    ModuleSpec {
        name: "test-asset".into(),
        resource: "test-assets".into(),
        title: "资产管理".into(),
        title_i18n: BTreeMap::new(),
        fields: Vec::new(),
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
    let sources = BTreeMap::from([
        (
            "Cargo.toml".into(),
            "[workspace]\ndefault-members = [\".\"]\nmembers = [\".\"]\n[dependencies]\n".into(),
        ),
        (
            "src/modules/mod.rs".into(),
            "pub fn router() {\n    Router::new()\n}\n".into(),
        ),
        (
            "migrations/0007_previous.sql".into(),
            "-- prior migration".into(),
        ),
    ]);
    Memory(WorkspaceSnapshot {
        paths: sources.keys().cloned().collect::<BTreeSet<_>>(),
        sources,
    })
}
#[test]
fn preview_has_no_grants_and_uses_next_migration() {
    let plan = QueryHandler(memory()).preview(&spec(), false).unwrap();
    assert!(plan.files()["Cargo.toml"].contains("default-members = [\".\"]"));
    let sql = &plan.files()["migrations/0008_test_asset.sql"];
    assert!(!sql.contains("INSERT INTO flare_iam_role_permissions"));
    assert!(
        QueryHandler(memory())
            .preview(&spec(), true)
            .unwrap()
            .files()["migrations/0008_test_asset.sql"]
            .contains("INSERT INTO flare_iam_role_permissions")
    );
    assert!(!plan.files()["frontend/admin/src/views/TestAssetView.vue"].contains("NInputNumber"));
    assert!(!plan.files()["frontend/admin/src/views/TestAssetView.vue"].contains("NSwitch"));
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
        s.fields.push(Field {
            name: name.into(),
            label: "字段".into(),
            label_i18n: BTreeMap::new(),
            kind: FieldType::String,
            max_length: None,
        });
        assert!(s.validate().is_err());
    }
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
    let field = Field {
        name: "notes".into(),
        label: "说明".into(),
        label_i18n: BTreeMap::new(),
        kind: FieldType::String,
        max_length: Some(20),
    };
    s.fields = vec![field.clone(), field];
    assert!(s.validate().is_err());
    s.fields.pop();
    s.fields[0].max_length = Some(0);
    assert!(s.validate().is_err());
    s.fields[0].max_length = Some(20);
    s.fields[0].kind = FieldType::Boolean;
    assert!(s.validate().is_err());
}
#[test]
fn escapes_script_and_sql_labels() {
    let mut s = spec();
    s.title = "</script>'资产".into();
    let plan = QueryHandler(memory()).preview(&s, false).unwrap();
    assert!(!plan.files()["frontend/admin/src/views/TestAssetView.vue"].contains("</script>'资产"));
    let catalog: serde_json::Value = serde_json::from_str(
        &plan.files()["frontend/admin/src/i18n/modules/test-asset/zh-CN.json"],
    )
    .unwrap();
    assert_eq!(catalog["module.test-asset.title"], s.title);
    assert!(plan.files()["migrations/0008_test_asset.sql"].contains("</script>''资产"));
}
#[test]
fn rejects_existing_paths_and_changed_registration() {
    let mut m = memory();
    m.0.paths.insert("src/modules/test_asset.rs".into());
    assert!(QueryHandler(m).preview(&spec(), false).is_err());
    let mut m = memory();
    m.0.sources
        .insert("src/modules/mod.rs".into(), "custom router".into());
    assert!(QueryHandler(m).preview(&spec(), false).is_err());
}
#[test]
fn preserves_types_and_optimistic_tenant_checks() {
    let mut s = spec();
    for (name, kind) in [
        ("notes", FieldType::String),
        ("amount", FieldType::Integer),
        ("enabled", FieldType::Boolean),
    ] {
        s.fields.push(Field {
            name: name.into(),
            label: name.into(),
            label_i18n: BTreeMap::new(),
            kind,
            max_length: None,
        });
    }
    let plan = QueryHandler(memory()).preview(&s, false).unwrap();
    let domain = &plan.files()["crates/flare-admin-test-asset/src/domain.rs"];
    for declaration in ["pub notes: String", "pub amount: i32", "pub enabled: bool"] {
        assert!(domain.contains(declaration));
    }
    let sql = &plan.files()["crates/flare-admin-test-asset/src/infrastructure.rs"];
    assert!(sql.contains("WHERE tenant_id=$1 AND id=$2 AND revision=$3"));
    assert!(!sql.contains("SELECT *"));
}
static NEXT: AtomicU64 = AtomicU64::new(0);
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
fn preview_is_read_only_and_stale_plan_cannot_write() {
    let f = Fixture::new();
    let workspace = f.workspace();
    let before = workspace.snapshot().unwrap();
    let plan = QueryHandler(workspace.clone())
        .preview(&spec(), false)
        .unwrap();
    assert_eq!(workspace.snapshot().unwrap(), before);
    fs::write(f.0.join("src/modules/mod.rs"), "user changes").unwrap();
    assert!(CommandHandler(workspace).generate(plan).is_err());
    assert_eq!(
        fs::read_to_string(f.0.join("src/modules/mod.rs")).unwrap(),
        "user changes"
    );
    assert!(!f.0.join("crates/flare-admin-test-asset").exists());
}
#[cfg(unix)]
#[test]
fn symlink_output_is_rejected() {
    let f = Fixture::new();
    let outside = Fixture::new();
    std::os::unix::fs::symlink(&outside.0, f.0.join("crates")).unwrap();
    let workspace = f.workspace();
    let plan = QueryHandler(workspace.clone())
        .preview(&spec(), false)
        .unwrap();
    assert!(CommandHandler(workspace).generate(plan).is_err());
    assert!(!outside.0.join("flare-admin-test-asset").exists());
}

#[test]
fn generates_localized_module_labels_and_menu_metadata() {
    let mut s = spec();
    s.title_i18n.insert("en-US".into(), "Test assets".into());
    s.fields.push(Field {
        name: "notes".into(),
        label: "备注".into(),
        label_i18n: BTreeMap::from([("en-US".into(), "Notes".into())]),
        kind: FieldType::String,
        max_length: Some(100),
    });
    let plan = QueryHandler(memory()).preview(&s, false).unwrap();
    assert!(
        plan.files()["frontend/admin/src/i18n/modules/test-asset/en-US.json"]
            .contains("Test assets")
    );
    assert!(
        plan.files()["frontend/admin/src/views/TestAssetView.vue"]
            .contains("module.test-asset.title")
    );
    assert!(!plan.files()["frontend/admin/src/views/TestAssetView.vue"].contains("localizedText"));
    assert!(plan.files()["frontend/admin/src/i18n/modules/test-asset.json"].contains("title_key"));
    let english: serde_json::Value = serde_json::from_str(
        &plan.files()["frontend/admin/src/i18n/modules/test-asset/en-US.json"],
    )
    .unwrap();
    assert_eq!(english["module.test-asset.field.notes"], "Notes");
    assert!(
        plan.files()["frontend/admin/src/views/TestAssetView.vue"]
            .contains("module.test-asset.field.notes")
    );
    s.title_i18n.insert("bad/tag".into(), "Invalid".into());
    assert!(s.validate().is_err());
}
