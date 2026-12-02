use crate::{
    Error, Result,
    domain::{FieldType, ModuleSpec},
};
use std::collections::BTreeMap;

fn js(value: &str) -> String {
    serde_json::to_string(value)
        .expect("string serialization is infallible")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}
fn html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn render(template: &str, values: &BTreeMap<&str, String>) -> Result<String> {
    let mut output = String::new();
    let mut rest = template;
    while let Some(start) = rest.find("@@") {
        output.push_str(&rest[..start]);
        let tail = &rest[start + 2..];
        let end = tail
            .find("@@")
            .ok_or_else(|| Error("Unclosed template token".into()))?;
        output.push_str(
            values
                .get(&tail[..end])
                .ok_or_else(|| Error(format!("Unknown template token {}", &tail[..end])))?,
        );
        rest = &tail[end + 2..];
    }
    output.push_str(rest);
    Ok(output)
}

pub fn files(
    spec: &ModuleSpec,
    migration: &str,
    grant_admin: bool,
) -> Result<BTreeMap<String, String>> {
    let fields = &spec.fields;
    let mut values = BTreeMap::from([
        ("name", spec.name.clone()),
        ("resource", spec.resource.clone()),
        ("snake", spec.snake()),
        ("Entity", spec.entity()),
        ("table", spec.table()),
        ("sql_title", format!("'{}'", spec.title.replace('\'', "''"))),
        ("title_key", js(&format!("module.{}.title", spec.name))),
        (
            "input_fields",
            fields
                .iter()
                .map(|f| format!("    pub {}: {},", f.name, f.rust_type()))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        (
            "validation",
            fields
                .iter()
                .filter(|f| f.kind == FieldType::String)
                .map(|f| {
                    format!(
                        "        string_length(&input.{}, \"{}\", 0, {})?;",
                        f.name,
                        f.name,
                        f.max()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        (
            "rust_defaults",
            fields
                .iter()
                .map(|f| format!("{}:{}", f.name, f.rust_default()))
                .collect::<Vec<_>>()
                .join(","),
        ),
        (
            "js_defaults",
            fields
                .iter()
                .map(|f| format!("{}:{}", f.name, f.js_default()))
                .collect::<Vec<_>>()
                .join(","),
        ),
        (
            "row_fields",
            fields
                .iter()
                .map(|f| format!("{}:row.get(\"{}\"),", f.name, f.name))
                .collect(),
        ),
        (
            "column_suffix",
            fields
                .iter()
                .map(|f| format!(",\\\"{}\\\"", f.name))
                .collect(),
        ),
        (
            "create_placeholders",
            fields
                .iter()
                .enumerate()
                .map(|(i, _)| format!(",${}", i + 4))
                .collect(),
        ),
        (
            "update_assignments",
            fields
                .iter()
                .enumerate()
                .map(|(i, f)| format!(",\\\"{}\\\"=${}", f.name, i + 6))
                .collect(),
        ),
        (
            "bindings",
            fields
                .iter()
                .map(|f| {
                    format!(
                        ".bind({}input.{})",
                        if f.kind == FieldType::String { "&" } else { "" },
                        f.name
                    )
                })
                .collect(),
        ),
        (
            "sql_fields",
            fields
                .iter()
                .map(|f| {
                    format!(
                        " \"{}\" {} NOT NULL,",
                        f.name,
                        match f.kind {
                            FieldType::String => format!("VARCHAR({})", f.max()),
                            FieldType::Integer => "INTEGER".into(),
                            FieldType::Boolean => "BOOLEAN".into(),
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        (
            "ts_fields",
            fields
                .iter()
                .map(|f| format!("{}:{};", f.name, f.ts_type()))
                .collect(),
        ),
        (
            "edit_fields",
            fields
                .iter()
                .map(|f| format!("{}:row.{}", f.name, f.name))
                .collect::<Vec<_>>()
                .join(","),
        ),
        (
            "columns",
            fields
                .iter()
                .map(|f| {
                    format!(
                        "{{title:t({}),key:{},minWidth:120{}}},",
                        js(&format!("module.{}.field.{}", spec.name, f.name)),
                        js(&f.name),
                        if f.kind == FieldType::Boolean {
                            format!(",render:row=>row.{}?t('common.yes'):t('common.no')", f.name)
                        } else {
                            String::new()
                        }
                    )
                })
                .collect(),
        ),
        (
            "widget_imports",
            format!(
                "{}{}",
                if fields.iter().any(|f| f.kind == FieldType::Integer) {
                    "NInputNumber,"
                } else {
                    ""
                },
                if fields.iter().any(|f| f.kind == FieldType::Boolean) {
                    "NSwitch,"
                } else {
                    ""
                }
            ),
        ),
    ]);
    let forms=fields.iter().map(|f| {
        let widget=match f.kind {
            FieldType::String=>format!("<n-input v-model:value=\"form.{}\" :maxlength=\"{}\" />",f.name,f.max()),
            FieldType::Integer=>format!("<n-input-number :value=\"form.{0}\" @update:value=\"v=>form.{0}=v ?? 0\" :min=\"-2147483648\" :max=\"2147483647\" :precision=\"0\" />",f.name),
            FieldType::Boolean=>format!("<n-switch v-model:value=\"form.{}\" />",f.name),
        };
        format!("<n-form-item :label=\"t({})\">{widget}</n-form-item>",html(&js(&format!("module.{}.field.{}",spec.name,f.name))))
    }).collect::<Vec<_>>().join("\n");
    values.insert("form_fields", forms);
    values.insert("grants",if grant_admin {
        format!("-- Explicit opt-in: append only this module's grants.\nINSERT INTO flare_iam_role_permissions(role_id,permission_id)\nSELECT r.id,p.id FROM flare_iam_roles r JOIN flare_iam_tenant_permissions tp ON tp.tenant_id=r.tenant_id JOIN flare_iam_permissions p ON p.id=tp.permission_id\nWHERE r.code='admin' AND (p.code='admin:{0}' OR p.code LIKE 'admin:{0}:%') ON CONFLICT DO NOTHING;",spec.resource)
    }else{String::new()});
    let base = format!("crates/flare-admin-{}", spec.name);
    let entries = [
        (
            format!("{base}/Cargo.toml"),
            include_str!("../templates/Cargo.toml.tpl"),
        ),
        (
            format!("{base}/src/lib.rs"),
            include_str!("../templates/lib.rs.tpl"),
        ),
        (
            format!("{base}/src/domain.rs"),
            include_str!("../templates/domain.rs.tpl"),
        ),
        (
            format!("{base}/src/application/mod.rs"),
            include_str!("../templates/application.rs.tpl"),
        ),
        (
            format!("{base}/src/application/commands.rs"),
            include_str!("../templates/commands.rs.tpl"),
        ),
        (
            format!("{base}/src/application/queries.rs"),
            include_str!("../templates/queries.rs.tpl"),
        ),
        (
            format!("{base}/src/infrastructure.rs"),
            include_str!("../templates/infrastructure.rs.tpl"),
        ),
        (
            format!("src/modules/{}.rs", spec.snake()),
            include_str!("../templates/http.rs.tpl"),
        ),
        (
            migration.into(),
            include_str!("../templates/migration.sql.tpl"),
        ),
        (
            format!("frontend/admin/src/api/{}.ts", spec.name),
            include_str!("../templates/api.ts.tpl"),
        ),
        (
            format!("frontend/admin/src/views/{}View.vue", spec.entity()),
            include_str!("../templates/View.vue.tpl"),
        ),
    ];
    let mut output: BTreeMap<String, String> = entries
        .into_iter()
        .map(|(path, text)| Ok((path, render(text, &values)?)))
        .collect::<Result<_>>()?;
    output.insert(format!("frontend/admin/src/i18n/modules/{}.json", spec.name), serde_json::to_string_pretty(&serde_json::json!({"code":format!("admin:{}",spec.resource),"name":spec.title,"title_key":format!("module.{}.title",spec.name)}))? + "\n");
    let locales: std::collections::BTreeSet<&str> = ["zh-CN", "en-US"]
        .into_iter()
        .chain(spec.title_i18n.keys().map(String::as_str))
        .chain(
            fields
                .iter()
                .flat_map(|field| field.label_i18n.keys().map(String::as_str)),
        )
        .collect();
    for locale in locales {
        let translated = |fallback: &str, translations: &BTreeMap<String, String>| {
            translations
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(locale))
                .or_else(|| {
                    translations.iter().find(|(key, _)| {
                        key.eq_ignore_ascii_case(locale.split('-').next().unwrap())
                    })
                })
                .map(|(_, value)| value.as_str())
                .unwrap_or(fallback)
                .to_owned()
        };
        let mut catalog = BTreeMap::from([(
            format!("module.{}.title", spec.name),
            translated(&spec.title, &spec.title_i18n),
        )]);
        for field in fields {
            catalog.insert(
                format!("module.{}.field.{}", spec.name, field.name),
                translated(&field.label, &field.label_i18n),
            );
        }
        output.insert(
            format!(
                "frontend/admin/src/i18n/modules/{}/{locale}.json",
                spec.name
            ),
            serde_json::to_string_pretty(&catalog)? + "\n",
        );
    }
    Ok(output)
}
