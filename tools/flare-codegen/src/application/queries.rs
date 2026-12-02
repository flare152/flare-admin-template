use super::{Plan, WorkspaceReadModel};
use crate::{Error, Result, domain::ModuleSpec};

pub struct QueryHandler<R>(pub R);
impl<R: WorkspaceReadModel> QueryHandler<R> {
    pub fn preview(&self, spec: &ModuleSpec, grant_admin: bool) -> Result<Plan> {
        spec.validate()?;
        let baseline = self.0.snapshot()?;
        let cargo = baseline
            .sources
            .get("Cargo.toml")
            .ok_or_else(|| Error("Missing Cargo.toml".into()))?;
        let routes = baseline
            .sources
            .get("src/modules/mod.rs")
            .ok_or_else(|| Error("Missing module router".into()))?;
        let name = &spec.name;
        if cargo.contains(&format!("\"crates/flare-admin-{name}\""))
            || baseline
                .paths
                .contains(&format!("crates/flare-admin-{name}"))
        {
            return Err(Error("Module already exists".into()));
        }
        let mut versions = std::collections::BTreeSet::new();
        for (path, text) in &baseline.sources {
            if path.starts_with("src/")
                && text.contains(&format!("\"/api/v1/admin/system/{}\"", spec.resource))
            {
                return Err(Error("API resource already exists".into()));
            }
            if path.starts_with("migrations/") {
                if text
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .any(|word| word == spec.table())
                    || text.contains(&format!("'admin:{}'", spec.resource))
                {
                    return Err(Error("Table or permission resource already exists".into()));
                }
                let number = path
                    .trim_start_matches("migrations/")
                    .split('_')
                    .next()
                    .unwrap_or("")
                    .parse::<u64>()
                    .map_err(|_| Error(format!("Invalid migration name: {path}")))?;
                if !versions.insert(number) {
                    return Err(Error("Duplicate migration versions".into()));
                }
            }
        }
        let version = versions
            .last()
            .copied()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| Error("Migration version overflow".into()))?;
        let migration = format!("migrations/{version:04}_{}.sql", spec.snake());
        let mut files = crate::templates::files(spec, &migration, grant_admin)?;
        let owned: Vec<_> = files.keys().cloned().collect();
        let manifest = serde_json::json!({"generator_version":1,"definition":spec,"migration":migration,"grant_admin":grant_admin,"files":owned});
        files.insert(
            format!(".flare/modules/{name}.json"),
            serde_json::to_string_pretty(&manifest)? + "\n",
        );
        for path in files.keys() {
            if baseline.paths.contains(path) {
                return Err(Error(format!("Refusing to overwrite {path}")));
            }
        }
        if cargo.matches("\nmembers = [").count() != 1
            || cargo.matches("[dependencies]").count() != 1
            || routes.matches("    Router::new()").count() != 1
        {
            return Err(Error(
                "Integration anchors changed; refusing partial registration".into(),
            ));
        }
        files.insert(
            "Cargo.toml".into(),
            cargo
                .replacen(
                    "\nmembers = [",
                    &format!("\nmembers = [\n    \"crates/flare-admin-{name}\","),
                    1,
                )
                .replacen(
                    "[dependencies]",
                    &format!("[dependencies]\nflare-admin-{name} = {{ path = \"crates/flare-admin-{name}\" }}"),
                    1,
                ),
        );
        files.insert(
            "src/modules/mod.rs".into(),
            format!("pub mod {};\n", spec.snake())
                + &routes.replacen(
                    "    Router::new()",
                    &format!(
                        "    Router::new()\n        .merge({}::router())",
                        spec.snake()
                    ),
                    1,
                ),
        );
        Ok(Plan { baseline, files })
    }
}
