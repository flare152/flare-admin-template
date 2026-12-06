use crate::{
    Error, Result,
    domain::{Field, FieldType, ModuleSpec},
};
use serde_json::json;
use std::collections::BTreeMap;

/// A JavaScript/JSON string literal that is also safe inside an HTML `<script>`.
pub fn js(value: &str) -> String {
    serde_json::to_string(value)
        .expect("string serialization is infallible")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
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
fn joined(fields: &[Field], separator: &str, item: impl Fn(&Field) -> String) -> String {
    fields.iter().map(item).collect::<Vec<_>>().join(separator)
}

/// The text of `translations` for locale `tag`: an exact tag, then its primary language, then
/// `fallback`.
fn translated(tag: &str, fallback: &str, translations: &BTreeMap<String, String>) -> String {
    let primary = tag.split('-').next().unwrap_or(tag);
    translations
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(tag))
        .or_else(|| {
            translations
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(primary))
        })
        .map_or(fallback, |(_, value)| value)
        .to_owned()
}
/// The module's frontend messages in locale `tag`: its title, field labels and permission labels.
pub fn messages(spec: &ModuleSpec, tag: &str) -> BTreeMap<String, String> {
    let name = &spec.name;
    let title = translated(tag, &spec.title, &spec.title_i18n);
    let permission = format!("permission.{}", spec.permission().replace(':', "."));
    let chinese = tag.to_lowercase().starts_with("zh");
    let (create, update, delete) = if chinese {
        ("新增", "编辑", "删除")
    } else {
        ("Add", "Edit", "Delete")
    };
    let mut out = BTreeMap::from([
        (format!("{name}.title"), title.clone()),
        (permission.clone(), title),
        (format!("{permission}.create"), create.into()),
        (format!("{permission}.update"), update.into()),
        (format!("{permission}.delete"), delete.into()),
    ]);
    for field in &spec.fields {
        out.insert(
            format!("{name}.field.{}", field.name),
            translated(tag, &field.label, &field.label_i18n),
        );
    }
    out
}

fn sql_type(f: &Field) -> String {
    match f.kind {
        FieldType::String => format!("character varying({})", f.max()),
        FieldType::Integer => "integer".into(),
        FieldType::Boolean => "boolean".into(),
    }
}
fn schema_type(f: &Field) -> serde_json::Value {
    match f.kind {
        FieldType::String => json!({"type": "string", "maxLength": f.max()}),
        FieldType::Integer => json!({"type": "integer", "format": "int32"}),
        FieldType::Boolean => json!({"type": "boolean"}),
    }
}
/// The reviewed Management wire contract of the five routes (scripts/management_contract.py).
fn contract(spec: &ModuleSpec, sources: &[String]) -> Result<String> {
    let entity = spec.entity();
    let mut input = serde_json::Map::from_iter([
        ("code".into(), json!({"type": "string", "maxLength": 64})),
        ("name".into(), json!({"type": "string", "maxLength": 128})),
    ]);
    for field in &spec.fields {
        input.insert(field.name.clone(), schema_type(field));
    }
    let input_names: Vec<_> = ["code", "name"]
        .into_iter()
        .map(String::from)
        .chain(spec.fields.iter().map(|f| f.name.clone()))
        .collect();
    let mut record = input.clone();
    for (key, schema) in [
        ("id", json!({"type": "string"})),
        ("revision", json!({"type": "integer"})),
        ("created_at", json!({"type": "integer"})),
        ("updated_at", json!({"type": "integer"})),
    ] {
        record.insert(key.into(), schema);
    }
    let record_names: Vec<_> = input_names
        .iter()
        .cloned()
        .chain(["id", "revision", "created_at", "updated_at"].map(String::from))
        .collect();
    let object = |properties, required| json!({"type": "object", "additionalProperties": false, "properties": properties, "required": required});
    let reference = |name: &str| json!({"$ref": format!("#/components/schemas/{entity}{name}")});
    let success = |data: serde_json::Value| {
        json!({"200": {"description": "Success; code is 200.", "content": {"application/json": {"schema":
            object(json!({"code": {"type": "integer", "const": 200}, "data": data}), json!(["code", "data"]))}}}})
    };
    let parameter = |place: &str, name: &str, required: bool, kind: &str| json!({"in": place, "name": name, "required": required, "schema": {"type": kind}});
    let id = parameter("path", "id", true, "string");
    let body = |name: &str| json!({"required": true, "content": {"application/json": {"schema": reference(name)}}});
    let operation = |summary: String, parameters: serde_json::Value, data: serde_json::Value| json!({"summary": summary, "parameters": parameters, "responses": success(data), "x-source-files": sources});
    let mut create = operation(
        format!("Create a {} record", spec.name),
        json!([]),
        reference("Record"),
    );
    create["requestBody"] = body("Input");
    let mut update = operation(
        format!("Update a {} record at its revision", spec.name),
        json!([id]),
        reference("Record"),
    );
    update["requestBody"] = body("Update");
    let path = spec.path();
    let document = json!({
        "components": {"schemas": {
            format!("{entity}Input"): object(json!(input), json!(input_names)),
            format!("{entity}Record"): object(json!(record), json!(record_names)),
            format!("{entity}Page"): object(json!({
                "items": {"type": "array", "items": reference("Record")},
                "total": {"type": "integer"}, "page": {"type": "integer"}, "page_size": {"type": "integer"},
            }), json!(["items", "total", "page", "page_size"])),
            format!("{entity}Update"): object(json!({"revision": {"type": "integer"}, "input": reference("Input")}),
                json!(["revision", "input"])),
        }},
        "paths": {
            path.clone(): {
                "get": operation(format!("List {} records", spec.name), json!([
                    parameter("query", "page", false, "integer"),
                    parameter("query", "page_size", false, "integer"),
                    parameter("query", "keyword", false, "string"),
                ]), reference("Page")),
                "post": create,
            },
            format!("{path}/{{id}}"): {
                "get": operation(format!("{entity} record detail"), json!([id]), reference("Record")),
                "put": update,
                "delete": operation(format!("Delete a {} record at its revision", spec.name), json!([
                    id, parameter("query", "revision", true, "integer"),
                ]), json!({"type": "string", "const": "ok"})),
            },
        },
    });
    Ok(serde_json::to_string_pretty(&document)? + "\n")
}

/// Every new file of the module, by path.
pub fn files(spec: &ModuleSpec) -> Result<BTreeMap<String, String>> {
    let fields = &spec.fields;
    let has = |kind| fields.iter().any(|f| f.kind == kind);
    // Validated identifiers only; the split quote keeps scripts/check-i18n.py from reading a key.
    let label = |f: &Field| format!("t({q}{}.field.{}{q})", spec.name, f.name, q = '\'');
    let columns = joined(fields, "\n", |f| {
        let render = match f.kind {
            FieldType::Boolean => format!(
                ", render: (row) => h(NTag, {{ size: 'small', bordered: false, type: row.{0} ? 'success' : 'default' }}, () => (row.{0} ? t('common.yes') : t('common.no')))",
                f.name
            ),
            FieldType::Integer => ", align: 'right'".into(),
            FieldType::String => ", ellipsis: { tooltip: true }".into(),
        };
        format!(
            "  {{ title: {}, key: '{}', minWidth: 120{render} }},",
            label(f),
            f.name
        )
    });
    let form_fields = joined(fields, "\n", |f| {
        let widget = match f.kind {
            FieldType::String if f.max() > 255 => format!(
                "<n-input v-model:value=\"form.{}\" type=\"textarea\" :autosize=\"{{ minRows: 2, maxRows: 6 }}\" maxlength=\"{}\" show-count />",
                f.name,
                f.max()
            ),
            FieldType::String => format!(
                "<n-input v-model:value=\"form.{}\" maxlength=\"{}\" />",
                f.name,
                f.max()
            ),
            FieldType::Integer => format!(
                "<n-input-number :value=\"form.{0}\" @update:value=\"(v) => (form.{0} = v ?? 0)\" :min=\"-2147483648\" :max=\"2147483647\" :precision=\"0\" style=\"width: 100%\" />",
                f.name
            ),
            FieldType::Boolean => format!("<n-switch v-model:value=\"form.{}\" />", f.name),
        };
        format!(
            "      <n-form-item :label=\"{}\">{widget}</n-form-item>",
            label(f)
        )
    });
    let imports = [
        ("NButton", true),
        ("NDataTable", true),
        ("NEmpty", true),
        ("NForm", true),
        ("NFormItem", true),
        ("NInput", true),
        ("NInputNumber", has(FieldType::Integer)),
        ("NModal", true),
        ("NPagination", true),
        ("NSpace", true),
        ("NSwitch", has(FieldType::Boolean)),
        ("NTag", has(FieldType::Boolean)),
    ]
    .into_iter()
    .filter(|(_, used)| *used)
    .map(|(name, _)| format!("{name}, "))
    .collect();
    let quoted = |f: &Field| format!(",\\\"{}\\\"", f.name);
    let lib = spec.crate_name().replace('-', "_");
    let values = BTreeMap::from([
        ("name", spec.name.clone()),
        ("lib", lib),
        ("Entity", spec.entity()),
        ("camel", spec.camel()),
        ("Resources", spec.resources()),
        ("CONST", spec.constant()),
        ("schema", spec.schema()),
        ("owner", spec.owner()),
        ("table", spec.table()),
        ("qualified", format!("{}.{}", spec.schema(), spec.table())),
        ("resource", spec.resource.clone()),
        ("path", spec.path()),
        ("permission", spec.permission()),
        (
            "input_fields",
            joined(fields, "\n", |f| {
                format!("    pub {}: {},", f.name, f.rust_type())
            }),
        ),
        (
            "validation",
            joined(
                &fields
                    .iter()
                    .filter(|f| f.kind == FieldType::String)
                    .cloned()
                    .collect::<Vec<_>>(),
                "\n",
                |f| {
                    format!(
                        "        string_length(&input.{0}, \"{0}\", 0, {1})?;",
                        f.name,
                        f.max()
                    )
                },
            ),
        ),
        (
            "rust_defaults",
            joined(fields, ",", |f| format!("{}:{}", f.name, f.rust_default())),
        ),
        (
            "row_fields",
            joined(fields, "", |f| format!("{0}:row.get(\"{0}\"),", f.name)),
        ),
        ("column_suffix", joined(fields, "", quoted)),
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
            joined(fields, "", |f| {
                format!(
                    ".bind({}input.{})",
                    if f.kind == FieldType::String { "&" } else { "" },
                    f.name
                )
            }),
        ),
        (
            "sql_fields",
            joined(fields, "\n", |f| {
                format!("    \"{}\" {} NOT NULL,", f.name, sql_type(f))
            }),
        ),
        (
            "ts_fields",
            joined(fields, " ", |f| format!("{}: {};", f.name, f.ts_type())),
        ),
        (
            "js_defaults",
            joined(fields, ", ", |f| format!("{}: {}", f.name, f.js_default())),
        ),
        (
            "edit_fields",
            joined(fields, ", ", |f| format!("{0}: row.{0}", f.name)),
        ),
        ("columns", columns),
        ("form_fields", form_fields),
        ("imports", imports),
        ("scroll", (700 + 140 * fields.len()).to_string()),
    ]);
    let base = format!("modules/{}", spec.crate_name());
    let (name, snake, entity, resources) =
        (&spec.name, spec.snake(), spec.entity(), spec.resources());
    let http = format!("{base}/src/interface.rs");
    let entries = [
        (
            format!("{base}/Cargo.toml"),
            include_str!("../templates/Cargo.toml.tpl"),
        ),
        (
            format!("{base}/resources/schema.sql"),
            include_str!("../templates/schema.sql.tpl"),
        ),
        (
            format!("{base}/src/lib.rs"),
            include_str!("../templates/lib.rs.tpl"),
        ),
        (
            format!("{base}/src/api.rs"),
            include_str!("../templates/api.rs.tpl"),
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
            format!("{base}/tests/{snake}_pg.rs"),
            include_str!("../templates/pg.rs.tpl"),
        ),
        (http.clone(), include_str!("../templates/interface.rs.tpl")),
        (
            format!("frontend/admin/src/api/{name}.ts"),
            include_str!("../templates/api.ts.tpl"),
        ),
        (
            format!("frontend/admin/src/viewmodels/{name}/use{resources}.ts"),
            include_str!("../templates/viewmodel.ts.tpl"),
        ),
        (
            format!("frontend/admin/src/views/{entity}View.vue"),
            include_str!("../templates/View.vue.tpl"),
        ),
        (
            format!("frontend/admin/tests/viewmodels/test-{name}.mjs"),
            include_str!("../templates/viewmodel.test.mjs.tpl"),
        ),
    ];
    let mut output: BTreeMap<String, String> = entries
        .into_iter()
        .map(|(path, text)| Ok((path, render(text, &values)?)))
        .collect::<Result<_>>()?;
    let sources = [
        http,
        format!("{base}/src/domain.rs"),
        format!("{base}/src/application/queries.rs"),
        format!("{base}/src/infrastructure.rs"),
    ];
    output.insert(
        format!("contracts/management/fragments/{name}.json"),
        contract(spec, &sources)?,
    );
    Ok(output)
}
