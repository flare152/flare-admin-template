use crate::{Error, Result};
use std::collections::BTreeMap;
pub type Translations = BTreeMap<String, String>;

pub fn validate_translations(values: &Translations, max: usize) -> Result<()> {
    if values.len() > 20
        || values.iter().any(|(locale, text)| {
            locale.len() > 35
                || locale.len() < 2
                || !locale
                    .split('-')
                    .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
                || text.trim().is_empty()
                || text.chars().count() > max
        })
    {
        return Err(Error::bad(
            "多语言配置无效：最多 20 种语言，语言代码和文本长度须合法",
        ));
    }
    Ok(())
}

pub fn translated<'a>(values: &'a Translations, locale: &str, fallback: &'a str) -> &'a str {
    values
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(locale))
        .or_else(|| {
            values.iter().find(|(key, _)| {
                key.eq_ignore_ascii_case(locale.split('-').next().unwrap_or(locale))
            })
        })
        .map(|(_, value)| value.as_str())
        .unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_and_falls_back_without_changing_source() {
        let values = BTreeMap::from([("en-US".into(), "Enabled".into())]);
        assert!(validate_translations(&values, 128).is_ok());
        assert_eq!(translated(&values, "en-us", "启用"), "Enabled");
        assert_eq!(translated(&values, "fr-FR", "启用"), "启用");
        assert!(
            validate_translations(&BTreeMap::from([("en/US".into(), "x".into())]), 128).is_err()
        );
        assert!(validate_translations(&BTreeMap::from([("en".into(), "".into())]), 128).is_err());
    }
}
