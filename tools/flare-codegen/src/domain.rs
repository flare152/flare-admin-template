use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleSpec {
    pub name: String,
    pub resource: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub title_i18n: BTreeMap<String, String>,
    #[serde(default)]
    pub fields: Vec<Field>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub label_i18n: BTreeMap<String, String>,
    #[serde(rename = "type")]
    pub kind: FieldType,
    pub max_length: Option<usize>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FieldType {
    String,
    Integer,
    Boolean,
}
const RESERVED: &str = "as break const continue crate else enum extern false fn for if impl in let loop match mod move mut pub ref return self static struct super trait true type unsafe use where while async await dyn abstract become box do final macro override priv typeof unsized virtual yield try gen select from table column constraint primary foreign references unique check default order group by limit offset insert update delete create drop alter join inner outer left right full union user current_user null all distinct case when then end asc desc index values returning";
fn identifier(value: &str, separator: char, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && !RESERVED.split_whitespace().any(|r| r == value)
        && value.split(separator).all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
        && value.as_bytes()[0].is_ascii_lowercase()
}
fn label(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= 64
        && !value.chars().any(char::is_control)
        && !value.contains("@@")
}
impl ModuleSpec {
    pub fn from_json(text: &str) -> Result<Self> {
        let spec: Self = serde_json::from_str(text)?;
        spec.validate()?;
        Ok(spec)
    }
    pub fn validate(&self) -> Result<()> {
        if !identifier(&self.name, '-', 36)
            || !identifier(&self.resource, '-', 38)
            || !label(&self.title)
        {
            return Err(Error("Invalid name, resource or title".into()));
        }
        if [
            "Input",
            "Postgres",
            "Error",
            "Result",
            "Page",
            "TenantId",
            "CommandHandler",
            "QueryHandler",
            "Record",
            "RecordPage",
        ]
        .contains(&self.entity().as_str())
        {
            return Err(Error("Module name conflicts with a generated type".into()));
        }
        if self.fields.len() > 20 {
            return Err(Error("At most 20 custom fields are supported".into()));
        }
        for texts in
            std::iter::once(&self.title_i18n).chain(self.fields.iter().map(|f| &f.label_i18n))
        {
            if texts.len() > 20
                || texts.iter().any(|(key, value)| {
                    key.len() < 2
                        || key.len() > 35
                        || !key
                            .split('-')
                            .all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_alphanumeric()))
                        || !label(value)
                })
            {
                return Err(Error("Invalid localized title or label".into()));
            }
        }
        let mut seen = std::collections::HashSet::from([
            "id",
            "tenant_id",
            "code",
            "name",
            "revision",
            "created_at",
            "updated_at",
        ]);
        for f in &self.fields {
            if !identifier(&f.name, '_', 40) || !seen.insert(&f.name) || !label(&f.label) {
                return Err(Error(format!(
                    "Invalid, duplicate or reserved field: {}",
                    f.name
                )));
            }
            match f.kind {
                FieldType::String if !(1..=4000).contains(&f.max_length.unwrap_or(255)) => {
                    return Err(Error("max_length must be in 1..4000".into()));
                }
                FieldType::Integer | FieldType::Boolean if f.max_length.is_some() => {
                    return Err(Error("max_length applies only to string fields".into()));
                }
                _ => {}
            }
        }
        Ok(())
    }
    pub fn entity(&self) -> String {
        self.name
            .split('-')
            .map(|part| {
                let mut chars = part.chars();
                chars.next().unwrap_or_default().to_uppercase().to_string() + chars.as_str()
            })
            .collect()
    }
    pub fn snake(&self) -> String {
        self.name.replace('-', "_")
    }
    /// lowerCamel of the name: `testAsset`.
    pub fn camel(&self) -> String {
        let entity = self.entity();
        entity[..1].to_lowercase() + &entity[1..]
    }
    /// PascalCase of the resource, the viewmodel's noun: `useTestAssets`.
    pub fn resources(&self) -> String {
        self.resource
            .split('-')
            .map(|part| part[..1].to_uppercase() + &part[1..])
            .collect()
    }
    pub fn crate_name(&self) -> String {
        format!("flare-admin-{}", self.name)
    }
    /// The context's PostgreSQL schema; the resource limit keeps every derived name under 63 bytes.
    pub fn schema(&self) -> String {
        format!("platform_{}", self.snake())
    }
    pub fn owner(&self) -> String {
        format!("{}_owner", self.schema())
    }
    /// Table name without prefix (naming §4); always used schema-qualified.
    pub fn table(&self) -> String {
        self.resource.replace('-', "_")
    }
    pub fn permission(&self) -> String {
        format!("admin:{}", self.resource)
    }
    /// Every permission code the module registers: read, then its three commands.
    pub fn permissions(&self) -> [String; 4] {
        let read = self.permission();
        [
            format!("{read}:create"),
            format!("{read}:update"),
            format!("{read}:delete"),
            read,
        ]
    }
    /// The generated frontend constant of [`Self::permission`].
    pub fn constant(&self) -> String {
        constant(&self.permission())
    }
    pub fn path(&self) -> String {
        format!("/api/v1/admin/system/{}", self.resource)
    }
}
/// A permission code's frontend constant, named as scripts/permissions_catalog.py names it.
pub fn constant(code: &str) -> String {
    code.to_uppercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}
impl Field {
    pub fn rust_type(&self) -> &str {
        match self.kind {
            FieldType::String => "String",
            FieldType::Integer => "i32",
            FieldType::Boolean => "bool",
        }
    }
    pub fn ts_type(&self) -> &str {
        match self.kind {
            FieldType::String => "string",
            FieldType::Integer => "number",
            FieldType::Boolean => "boolean",
        }
    }
    pub fn rust_default(&self) -> &str {
        match self.kind {
            FieldType::String => "String::new()",
            FieldType::Integer => "0",
            FieldType::Boolean => "false",
        }
    }
    pub fn js_default(&self) -> &str {
        match self.kind {
            FieldType::String => "''",
            FieldType::Integer => "0",
            FieldType::Boolean => "false",
        }
    }
    pub fn max(&self) -> usize {
        self.max_length.unwrap_or(255)
    }
}
