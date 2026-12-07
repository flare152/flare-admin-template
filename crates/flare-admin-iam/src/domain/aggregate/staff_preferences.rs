//! A staff member's own console preferences. Only the keys the member changed are stored; the
//! console merges them over its own defaults, so a deployment can change a default for everyone
//! who never touched it.
use flare_admin_kernel::{Error, Result};
use serde::{Deserialize, Serialize};

pub const MAX_PINNED_TABS: usize = 12;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaffPreferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density: Option<Density>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_breadcrumb: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_tabs: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab_cache: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned_tabs: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_refresh: Option<RowRefresh>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Light,
    Dark,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    Comfortable,
    Compact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutMode {
    Side,
    Top,
    Mix,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowRefresh {
    Row,
    Table,
}

impl StaffPreferences {
    pub fn validate(&self) -> Result<()> {
        if self.primary_color.as_deref().is_some_and(|c| !hex_color(c)) {
            return Err(Error::bad("error.preferences.primary_color"));
        }
        if self
            .locale
            .as_deref()
            .is_some_and(|l| l != "auto" && !locale_tag(l))
        {
            return Err(Error::bad("error.preferences.locale"));
        }
        if let Some(tabs) = &self.pinned_tabs {
            let mut seen = std::collections::BTreeSet::new();
            if tabs.len() > MAX_PINNED_TABS
                || tabs
                    .iter()
                    .any(|t| !route_name(t) || !seen.insert(t.as_str()))
            {
                return Err(Error::bad("error.preferences.pinned_tabs"));
            }
        }
        Ok(())
    }
}

/// `#rrggbb`, lowercase.
fn hex_color(v: &str) -> bool {
    v.len() == 7
        && v.starts_with('#')
        && v[1..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `zh`, `zh-CN`, `fil-PH`.
fn locale_tag(v: &str) -> bool {
    let (lang, region) = v.split_once('-').unwrap_or((v, ""));
    (2..=3).contains(&lang.len())
        && lang.bytes().all(|b| b.is_ascii_lowercase())
        && (region.is_empty()
            || (region.len() == 2 && region.bytes().all(|b| b.is_ascii_uppercase())))
        && !(v.contains('-') && region.is_empty())
}

/// A console route name: what the pinned tab reopens. The console drops names it no longer has.
fn route_name(v: &str) -> bool {
    let mut bytes = v.bytes();
    let alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    (1..=64).contains(&v.len())
        && bytes.next().is_some_and(alnum)
        && bytes.all(|b| alnum(b) || matches!(b, b'_' | b'.' | b':' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(v: serde_json::Value) -> std::result::Result<StaffPreferences, serde_json::Error> {
        serde_json::from_value(v)
    }

    #[test]
    fn a_full_document_round_trips_and_validates() {
        let doc = serde_json::json!({
            "theme": "system", "primary_color": "#315de5", "density": "compact", "layout": "mix",
            "show_breadcrumb": false, "show_tabs": true, "tab_cache": true,
            "pinned_tabs": ["rbac-employees", "admin:jobs"], "row_refresh": "row", "locale": "zh-CN"
        });
        let p = parse(doc.clone()).unwrap();
        p.validate().unwrap();
        assert_eq!(serde_json::to_value(&p).unwrap(), doc);
    }

    #[test]
    fn only_changed_keys_are_stored() {
        let p = parse(serde_json::json!({"tab_cache": true})).unwrap();
        p.validate().unwrap();
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            serde_json::json!({"tab_cache": true})
        );
        assert_eq!(
            serde_json::to_value(StaffPreferences::default()).unwrap(),
            serde_json::json!({})
        );
        assert!(
            parse(serde_json::json!({"locale": "auto"}))
                .unwrap()
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn unknown_keys_and_values_are_rejected() {
        assert!(parse(serde_json::json!({"font": "serif"})).is_err());
        assert!(parse(serde_json::json!({"theme": "sepia"})).is_err());
        assert!(parse(serde_json::json!({"layout": "float"})).is_err());
        assert!(parse(serde_json::json!({"row_refresh": "page"})).is_err());
    }

    #[test]
    fn malformed_strings_are_rejected() {
        for doc in [
            serde_json::json!({"primary_color": "#315DE5"}),
            serde_json::json!({"primary_color": "red"}),
            serde_json::json!({"primary_color": "#31"}),
            serde_json::json!({"locale": "zh_CN"}),
            serde_json::json!({"locale": "zh-"}),
            serde_json::json!({"locale": "ZH"}),
            serde_json::json!({"pinned_tabs": ["Employees"]}),
            serde_json::json!({"pinned_tabs": ["-jobs"]}),
            serde_json::json!({"pinned_tabs": [""]}),
            serde_json::json!({"pinned_tabs": ["jobs", "jobs"]}),
            serde_json::json!({"pinned_tabs": ["a/b"]}),
        ] {
            assert!(parse(doc.clone()).unwrap().validate().is_err(), "{doc}");
        }
        let thirteen: Vec<String> = (0..=MAX_PINNED_TABS).map(|i| format!("r{i}")).collect();
        let p = parse(serde_json::json!({ "pinned_tabs": thirteen })).unwrap();
        assert!(p.validate().is_err());
    }
}
