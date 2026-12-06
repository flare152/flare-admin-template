use super::{Plan, WorkspaceReadModel};
use crate::{
    Error, Result,
    domain::{ModuleSpec, constant},
    registration::{self, IAM_ROUTES, PERMISSION_CATALOG, PLATFORM_ROUTES},
};

pub struct QueryHandler<R>(pub R);
impl<R: WorkspaceReadModel> QueryHandler<R> {
    /// The complete plan: the module's new files and its registration in the host's shared
    /// files. Refuses any conflict with an existing module before rendering anything.
    pub fn preview(&self, spec: &ModuleSpec) -> Result<Plan> {
        spec.validate()?;
        let baseline = self.0.snapshot()?;
        let sources = &baseline.sources;
        let text = |path: &str| sources.get(path).map(String::as_str).unwrap_or_default();
        let crate_name = spec.crate_name();
        // Business modules live in modules/; a name a platform crate in crates/ already holds is
        // taken as well.
        if ["crates", "modules"].iter().any(|dir| {
            text("Cargo.toml").contains(&format!("\"{dir}/{crate_name}\""))
                || baseline.paths.contains(&format!("{dir}/{crate_name}"))
        }) {
            return Err(Error("Module already exists".into()));
        }
        // Every route table: the IAM and platform tables and each business module's rows.
        let routes: String = sources
            .iter()
            .filter(|(path, _)| {
                [IAM_ROUTES, PLATFORM_ROUTES].contains(&path.as_str())
                    || registration::is_module_routes(path)
            })
            .map(|(_, text)| text.as_str())
            .collect();
        let (path, permission) = (spec.path(), spec.permission());
        if routes.contains(&format!("\"{path}\"")) || routes.contains(&format!("\"{path}/")) {
            return Err(Error("API resource already exists".into()));
        }
        if routes.contains(&format!("\"{permission}\""))
            || routes.contains(&format!("\"{permission}:"))
        {
            return Err(Error(format!("Permission {permission} already exists")));
        }
        let (schema, owner) = (spec.schema(), spec.owner());
        if text("server/resources/db-roles.sql").contains(&format!("'{owner}'"))
            || sources.iter().any(|(path, sql)| {
                path.ends_with(".sql") && sql.contains(&format!("CREATE SCHEMA {schema};"))
            })
        {
            return Err(Error(format!("Schema {schema} already exists")));
        }
        let resource = &spec.resource;
        let routing = [
            text("frontend/admin/src/router/menu.ts"),
            text("frontend/admin/src/router/index.ts"),
        ]
        .concat();
        if ["key", "route_name", "path", "name"]
            .iter()
            .any(|field| routing.contains(&format!("{field}: '{resource}'")))
            || text("frontend/admin/src/i18n/index.ts").contains(&format!("\n  {resource}: "))
            || text("frontend/admin/src/i18n/index.ts").contains(&format!("\n  '{resource}': "))
        {
            return Err(Error(format!("Frontend route {resource} already exists")));
        }
        let namespace = format!("\"{}.", spec.name);
        let labels = format!("\"permission.{}", permission.replace(':', "."));
        if sources.iter().any(|(path, catalog)| {
            path.starts_with("frontend/admin/src/i18n/locales/")
                && (catalog.contains(&namespace)
                    || catalog.contains(&format!("{labels}\""))
                    || catalog.contains(&format!("{labels}.")))
        }) {
            return Err(Error(format!(
                "Message namespace {} already exists",
                spec.name
            )));
        }
        // Distinct codes can share a constant (`admin:a-b` and `admin:a:b`); the catalog would reject it.
        let catalog: serde_json::Value = serde_json::from_str(text(PERMISSION_CATALOG))
            .map_err(|e| Error(format!("{PERMISSION_CATALOG}: {e}")))?;
        let existing = catalog["permissions"]
            .as_array()
            .ok_or_else(|| Error(format!("{PERMISSION_CATALOG}: no permissions")))?;
        for code in spec.permissions() {
            let name = constant(&code);
            if let Some(other) = existing
                .iter()
                .filter_map(|p| p["code"].as_str())
                .find(|other| constant(other) == name)
            {
                return Err(Error(format!(
                    "Permission constant {name} of {code} collides with {other}"
                )));
            }
        }
        let mut files = crate::templates::files(spec)?;
        let created: Vec<_> = files.keys().cloned().collect();
        let edits = registration::edits(spec, sources)?;
        let manifest = serde_json::json!({
            "generator_version": 2,
            "definition": spec,
            "files": created,
            "registered_in": edits.keys().collect::<Vec<_>>(),
        });
        files.insert(
            format!(".flare/modules/{}.json", spec.name),
            serde_json::to_string_pretty(&manifest)? + "\n",
        );
        for path in files.keys() {
            if baseline.paths.contains(path) {
                return Err(Error(format!("Refusing to overwrite {path}")));
            }
        }
        files.extend(edits);
        Ok(Plan { baseline, files })
    }
}
