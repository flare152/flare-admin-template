use super::{Plan, WorkspaceReadModel};
use crate::{
    Error, Result,
    domain::ModuleSpec,
    registration::{self, IAM_ROUTES},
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
        if text("Cargo.toml").contains(&format!("\"crates/{crate_name}\""))
            || baseline.paths.contains(&format!("crates/{crate_name}"))
        {
            return Err(Error("Module already exists".into()));
        }
        let routes = [
            text("server/src/interface/http/routes.rs"),
            text(IAM_ROUTES),
        ]
        .concat();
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
