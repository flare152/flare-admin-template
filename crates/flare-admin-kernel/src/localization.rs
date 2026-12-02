use crate::{Result, fault::Fault};
use std::collections::BTreeMap;
pub type Translations = BTreeMap<String, String>;

pub fn validate_translations(values: &Translations, max: usize) -> Result<()> {
    let unique_locales: std::collections::HashSet<_> =
        values.keys().map(|key| key.to_ascii_lowercase()).collect();
    if unique_locales.len() != values.len()
        || values.len() > 20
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
        return Err(Fault::validation("error.localization.invalid").into());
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
        assert!(
            validate_translations(
                &BTreeMap::from([("en-US".into(), "A".into()), ("en-us".into(), "B".into())]),
                128
            )
            .is_err()
        );
        assert_eq!(
            translated(
                &BTreeMap::from([("en".into(), "Base".into())]),
                "en-US",
                "默认"
            ),
            "Base"
        );
    }
}
