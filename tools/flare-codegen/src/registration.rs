//! Registration of a generated context in the host's shared files. Every edit is a precise insert
//! at a named anchor; a missing or repeated anchor fails the whole plan before anything is written.
use crate::{Error, Result, domain::ModuleSpec};
use std::collections::BTreeMap;

/// Shared host files the generator reads and edits; the snapshot keeps their text.
pub const SHARED: [&str; 13] = [
    "Cargo.toml",
    "server/Cargo.toml",
    "server/src/interface/http/mod.rs",
    "server/src/interface/http/routes.rs",
    "server/src/bootstrap/initial/schema.rs",
    "server/src/bootstrap/initial/db_roles.rs",
    "server/src/bootstrap/wire/pools.rs",
    "server/resources/db-roles.sql",
    "frontend/admin/src/router/menu.ts",
    "frontend/admin/src/router/index.ts",
    "frontend/admin/src/i18n/index.ts",
    "frontend/admin/src/i18n/config.json",
    "scripts/test-pg.py",
];
/// Read only, for conflict checks: the IAM route table.
pub const IAM_ROUTES: &str = "crates/flare-admin-http/src/iam/mod.rs";
/// The generated permission catalog; new codes must not collide with its frontend constants.
pub const PERMISSION_CATALOG: &str = "contracts/admin/permissions.catalog.json";
const LOCALES: &str = "frontend/admin/src/i18n/locales";

fn anchor_error(path: &str, anchor: &str) -> Error {
    Error(format!(
        "{path}: anchor `{}` not found exactly once; register the module by hand",
        anchor.escape_debug()
    ))
}
fn unique(text: &str, path: &str, anchor: &str) -> Result<usize> {
    match text.match_indices(anchor).collect::<Vec<_>>()[..] {
        [(at, _)] => Ok(at),
        _ => Err(anchor_error(path, anchor)),
    }
}
/// `open` exactly once, then the first `close` after it: the byte range between them.
fn region(text: &str, path: &str, open: &str, close: &str) -> Result<(usize, usize)> {
    let start = unique(text, path, open)? + open.len();
    let end = text[start..]
        .find(close)
        .ok_or_else(|| anchor_error(path, close))?;
    Ok((start, start + end))
}
fn insert(text: &str, at: usize, item: &str) -> String {
    format!("{}{item}{}", &text[..at], &text[at..])
}
/// `item` placed right before the list's `close`.
fn append(text: &str, path: &str, open: &str, close: &str, item: &str) -> Result<String> {
    let (_, end) = region(text, path, open, close)?;
    Ok(insert(text, end, item))
}
fn after(text: &str, path: &str, anchor: &str, item: &str) -> Result<String> {
    Ok(insert(
        text,
        unique(text, path, anchor)? + anchor.len(),
        item,
    ))
}
/// `prefix` is `...: [&str; `; its length grows by one.
fn bump(text: &str, path: &str, prefix: &str) -> Result<String> {
    let start = unique(text, path, prefix)? + prefix.len();
    let digits = text[start..]
        .find(']')
        .ok_or_else(|| anchor_error(path, prefix))?;
    let length: usize = text[start..start + digits]
        .parse()
        .map_err(|_| anchor_error(path, prefix))?;
    Ok(format!(
        "{}{}{}",
        &text[..start],
        length + 1,
        &text[start + digits..]
    ))
}
/// A vertical list of string literals, one per line, kept sorted; the last item keeps its comma
/// style.
fn sorted(text: &str, path: &str, open: &str, close: &str, value: &str) -> Result<String> {
    let (start, end) = region(text, path, open, close)?;
    let lines: Vec<&str> = text[start..end].trim_start_matches('\n').lines().collect();
    let indent = lines
        .first()
        .map(|line| &line[..line.len() - line.trim_start().len()])
        .ok_or_else(|| anchor_error(path, open))?;
    let comma = lines.last().is_some_and(|line| line.ends_with(','));
    let mut items: Vec<String> = lines
        .iter()
        .map(|line| line.trim().trim_end_matches(',').to_owned())
        .collect();
    if items
        .iter()
        .any(|item| !(item.len() > 1 && item.starts_with('"') && item.ends_with('"')))
    {
        return Err(anchor_error(path, open));
    }
    items.push(format!("\"{value}\""));
    items.sort();
    let mut list = items
        .iter()
        .map(|item| format!("{indent}{item}"))
        .collect::<Vec<_>>()
        .join(",\n");
    if comma {
        list.push(',');
    }
    Ok(format!("{}\n{list}{}", &text[..start], &text[end..]))
}

/// The locale tags of `config.json`.
pub fn languages(config: &str) -> Result<Vec<String>> {
    let config: serde_json::Value = serde_json::from_str(config)?;
    let languages = config["languages"]
        .as_object()
        .ok_or_else(|| Error("frontend/admin/src/i18n/config.json: no languages".into()))?;
    Ok(languages.keys().cloned().collect())
}
pub fn locale_path(tag: &str) -> String {
    format!("{LOCALES}/{tag}.json")
}

/// A flat catalog in its canonical text: one `"key": "value"` line per entry, in file order.
fn catalog_entries(text: &str, path: &str) -> Result<Vec<(String, String)>> {
    let broken = || {
        Error(format!(
            "{path}: not a canonical flat catalog; add the keys by hand"
        ))
    };
    let body = text
        .strip_prefix("{\n")
        .and_then(|rest| rest.strip_suffix("\n}\n"))
        .ok_or_else(broken)?;
    let entries = body
        .split(",\n")
        .map(|line| {
            let line = line.strip_prefix("  ").ok_or_else(broken)?;
            let value: BTreeMap<String, String> =
                serde_json::from_str(&format!("{{{line}}}")).map_err(|_| broken())?;
            value.into_iter().next().ok_or_else(broken)
        })
        .collect::<Result<Vec<_>>>()?;
    if render_catalog(&entries)? != text {
        return Err(broken());
    }
    Ok(entries)
}
fn render_catalog(entries: &[(String, String)]) -> Result<String> {
    let lines = entries
        .iter()
        .map(|(key, value)| {
            Ok(format!(
                "  {}: {}",
                serde_json::to_string(key)?,
                serde_json::to_string(value)?
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(format!("{{\n{}\n}}\n", lines.join(",\n")))
}
/// `additions` merged into a catalog: each key before the first existing key that sorts after
/// it. Existing keys are never replaced.
pub fn add_messages(
    text: &str,
    path: &str,
    additions: &BTreeMap<String, String>,
) -> Result<String> {
    let mut entries = catalog_entries(text, path)?;
    for (key, value) in additions {
        if entries.iter().any(|(existing, _)| existing == key) {
            return Err(Error(format!("{path}: message key {key} already exists")));
        }
        let at = entries
            .iter()
            .position(|(existing, _)| existing > key)
            .unwrap_or(entries.len());
        entries.insert(at, (key.clone(), value.clone()));
    }
    render_catalog(&entries)
}

fn ts_key(value: &str) -> String {
    if value.contains('-') {
        format!("'{value}'")
    } else {
        value.to_owned()
    }
}

/// The edited text of each shared host file.
pub fn edits(
    spec: &ModuleSpec,
    sources: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>> {
    let source = |path: &str| {
        sources.get(path).ok_or_else(|| {
            Error(format!(
                "Missing {path}; not a project generated from this template"
            ))
        })
    };
    let (name, snake, schema, owner) = (&spec.name, spec.snake(), spec.schema(), spec.owner());
    let crate_name = spec.crate_name();
    let lib = crate_name.replace('-', "_");
    let mut out = BTreeMap::new();
    let mut put = |path: &str, text: String| out.insert(path.to_owned(), text);

    let path = "Cargo.toml";
    put(
        path,
        append(
            source(path)?,
            path,
            "\nmembers = [",
            "\n]",
            &format!("\n    \"crates/{crate_name}\","),
        )?,
    );
    let path = "server/Cargo.toml";
    put(
        path,
        after(
            source(path)?,
            path,
            "[dependencies]\n",
            &format!("{crate_name} = {{ path = \"../crates/{crate_name}\" }}\n"),
        )?,
    );
    let path = "server/src/interface/http/mod.rs";
    let text = source(path)?;
    let at = unique(text, path, "pub mod routes;\n")?;
    put(path, insert(text, at, &format!("pub mod {snake};\n")));

    let path = "server/src/interface/http/routes.rs";
    let (resource, permission) = (spec.path(), spec.permission());
    let handler = format!("crate::interface::http::{snake}");
    let rows = format!(
        "        GET \"{resource}\" => {handler}::list, Query, Permission(\"{permission}\"), [];\n\
         \x20       POST \"{resource}\" => {handler}::create, Command, Permission(\"{permission}:create\"), [];\n\
         \x20       GET \"{resource}/{{id}}\" => {handler}::detail, Query, Permission(\"{permission}\"), [];\n\
         \x20       PUT \"{resource}/{{id}}\" => {handler}::update, Command, Permission(\"{permission}:update\"), [];\n\
         \x20       DELETE \"{resource}/{{id}}\" => {handler}::delete, Command, Permission(\"{permission}:delete\"), [];\n"
    );
    put(
        path,
        append(
            source(path)?,
            path,
            "fn catalog() -> Vec<Route<AppState>> {\n    routes! {\n",
            "    }\n}",
            &rows,
        )?,
    );

    let path = "server/src/bootstrap/initial/schema.rs";
    let text = bump(source(path)?, path, "pub const SCHEMAS: [&str; ")?;
    let text = append(
        &text,
        path,
        "pub const SCHEMAS: [&str; ",
        "\n];",
        &format!("\n    {lib}::api::SCHEMA,"),
    )?;
    let text = append(
        &text,
        path,
        "for (part, owner) in SCHEMAS.iter().zip([",
        "\n        ]) {",
        &format!("\n            \"{snake}\","),
    )?;
    let text = sorted(
        &text,
        path,
        "assert_eq!(\n            schemas,\n            [",
        "\n            ]\n        );",
        &schema,
    )?;
    put(path, text);

    let owners = "owners CONSTANT text[] := ARRAY[";
    let path = "server/resources/db-roles.sql";
    put(
        path,
        append(source(path)?, path, owners, "];", &format!(", '{owner}'"))?,
    );
    let path = "server/src/bootstrap/initial/db_roles.rs";
    let text = bump(source(path)?, path, "pub const ROLES: [&str; ")?;
    let text = after(
        &text,
        path,
        "    \"platform_kernel_owner\",\n",
        &format!("    \"{owner}\",\n"),
    )?;
    put(
        path,
        append(&text, path, owners, "];", &format!(", '{owner}'"))?,
    );

    let path = "server/src/bootstrap/wire/pools.rs";
    let text = append(
        source(path)?,
        path,
        "n.nspname = ANY(ARRAY[",
        "])",
        &format!(",'{schema}'"),
    )?;
    let text = append(
        &text,
        path,
        "o.rolname = ANY(ARRAY[",
        "])",
        &format!(",'{owner}'"),
    )?;
    let text = append(
        &text,
        path,
        "// Fixed roles may only be created in this fresh owned cluster.",
        "\n        ] {",
        &format!("\n            \"{owner}\","),
    )?;
    put(path, text);

    let path = "scripts/test-pg.py";
    let text = source(path)?;
    let at = unique(
        text,
        path,
        "    # flare-codegen registers each generated context's CRUD suite above this line.\n",
    )?;
    put(
        path,
        insert(
            text,
            at,
            &format!(
                "    yield \"{snake}_pg\", runtime_context(\"cr\"), [\"-p\", \"{crate_name}\", \"--test\", \"{snake}_pg\"]\n"
            ),
        ),
    );

    let path = "frontend/admin/src/router/menu.ts";
    let entry = format!(
        "\n  {{\n    key: '{r}',\n    label: {label},\n    icon: CubeOutline,\n    route_name: '{r}',\n    path: '{r}',\n    permission: PERMISSIONS.{constant},\n    tenantOnly: true,\n    component: () => import('@/views/{entity}View.vue'),\n  }},",
        r = spec.resource,
        label = crate::templates::js(
            spec.title_i18n
                .iter()
                .find(|(tag, _)| tag.to_lowercase().starts_with("en"))
                .map_or(&spec.title, |(_, title)| title)
        ),
        constant = spec.constant(),
        entity = spec.entity(),
    );
    let text = source(path)?;
    if !text.contains("  CubeOutline,\n") {
        return Err(Error(format!("{path}: CubeOutline is not imported")));
    }
    put(
        path,
        append(
            text,
            path,
            "export const adminMenu: AdminMenuNode[] = [",
            "\n];\n",
            &entry,
        )?,
    );
    let path = "frontend/admin/src/i18n/index.ts";
    put(
        path,
        after(
            source(path)?,
            path,
            "const menuMessages: Record<string, string> = {\n",
            &format!("  {}: '{name}.title',\n", ts_key(&spec.resource)),
        )?,
    );
    for tag in languages(source("frontend/admin/src/i18n/config.json")?)? {
        let path = locale_path(&tag);
        let additions = crate::templates::messages(spec, &tag);
        put(&path, add_messages(source(&path)?, &path, &additions)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anchors_fail_loudly() {
        assert!(after("a b a", "f", "a", "x").is_err());
        assert!(after("b", "f", "a", "x").is_err());
        assert_eq!(after("a b", "f", "a ", "x").unwrap(), "a xb");
        assert!(
            append("[a, b] [c]", "f", "[", "]", ", z").is_err(),
            "open anchor twice"
        );
        assert_eq!(
            append("x[a] [c]", "f", "x[", "]", ", z").unwrap(),
            "x[a, z] [c]"
        );
        assert_eq!(
            bump("const A: [&str; 9] = [", "f", "const A: [&str; ").unwrap(),
            "const A: [&str; 10] = ["
        );
    }
    #[test]
    fn sorted_insert_keeps_the_last_comma_style() {
        let text = "x(\n    [\n        \"a\",\n        \"c\"\n    ]\n)";
        assert_eq!(
            sorted(text, "f", "x(\n    [", "\n    ]\n)", "b").unwrap(),
            "x(\n    [\n        \"a\",\n        \"b\",\n        \"c\"\n    ]\n)"
        );
        assert!(sorted("x[\n 1\n]", "f", "x[", "\n]", "b").is_err());
    }
    #[test]
    fn catalogs_insert_in_order_and_refuse_other_shapes() {
        let text = "{\n  \"a.b\": \"1\",\n  \"c.d\": \"2\"\n}\n";
        let additions = BTreeMap::from([("b.x".to_owned(), "“q”".to_owned())]);
        assert_eq!(
            add_messages(text, "f", &additions).unwrap(),
            "{\n  \"a.b\": \"1\",\n  \"b.x\": \"“q”\",\n  \"c.d\": \"2\"\n}\n"
        );
        assert!(add_messages("{\"a.b\": \"1\"}\n", "f", &additions).is_err());
        let taken = BTreeMap::from([("a.b".to_owned(), "x".to_owned())]);
        assert!(add_messages(text, "f", &taken).is_err());
    }
}
