use flare_admin_kernel::localization::{Translations, validate_translations};
use flare_admin_kernel::{Error, required};
use serde::Deserialize;
#[derive(Deserialize)]
pub struct Item {
    pub label: String,
    #[serde(default)]
    pub label_i18n: Translations,
    pub value: String,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default = "yes")]
    pub is_active: bool,
}
fn yes() -> bool {
    true
}
#[derive(Deserialize)]
pub struct Input {
    #[serde(default)]
    pub category_id: Option<String>,
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub name_i18n: Translations,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub description_i18n: Translations,
    #[serde(default = "yes")]
    pub is_active: bool,
    #[serde(default)]
    pub items: Vec<Item>,
}
fn validate(b: &Input) -> Result<(), Error> {
    if let Some(id) = &b.category_id {
        flare_admin_kernel::TenantId::new(id)?;
    }
    required(&b.code, "字典编码", 64)?;
    required(&b.name, "字典名称", 128)?;
    validate_translations(&b.name_i18n, 128)?;
    validate_translations(&b.description_i18n, 1000)?;
    if !b
        .code
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    {
        return Err(Error::bad("编码仅支持字母、数字、下划线和短横线"));
    }
    if b.items.len() > 200 || b.description.chars().count() > 1000 {
        return Err(Error::bad("字典最多 200 项，说明最多 1000 字"));
    }
    let mut values = std::collections::HashSet::new();
    for i in &b.items {
        required(&i.label, "字典标签", 128)?;
        validate_translations(&i.label_i18n, 128)?;
        required(&i.value, "字典值", 128)?;
        if !values.insert(i.value.trim()) {
            return Err(Error::bad("字典值不能重复"));
        }
    }
    Ok(())
}

/// Only validated dictionaries may enter the write repository.
pub struct Dictionary(Input);
impl Dictionary {
    pub fn create(input: Input) -> Result<Self, Error> {
        validate(&input)?;
        Ok(Self(input))
    }
    pub fn data(&self) -> &Input {
        &self.0
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_duplicate_normalized_values() {
        let b = Input {
            category_id: None,
            code: "state".into(),
            name: "状态".into(),
            name_i18n: Default::default(),
            description: String::new(),
            description_i18n: Default::default(),
            is_active: true,
            items: vec![
                Item {
                    label: "a".into(),
                    label_i18n: Default::default(),
                    value: "x".into(),
                    sort_order: 0,
                    is_active: true,
                },
                Item {
                    label: "b".into(),
                    label_i18n: Default::default(),
                    value: " x ".into(),
                    sort_order: 1,
                    is_active: true,
                },
            ],
        };
        assert!(Dictionary::create(b).is_err());
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CategoryInput {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub name_i18n: Translations,
    #[serde(default)]
    pub sort_order: i32,
}
pub struct Category(CategoryInput);
impl Category {
    pub fn create(input: CategoryInput) -> Result<Self, Error> {
        required(&input.code, "分类编码", 64)?;
        required(&input.name, "分类名称", 128)?;
        validate_translations(&input.name_i18n, 128)?;
        if !input
            .code
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            return Err(Error::bad("分类编码仅支持字母、数字、下划线和短横线"));
        }
        Ok(Self(input))
    }
    pub fn data(&self) -> &CategoryInput {
        &self.0
    }
}
