//! The template's catalogs (`resources/i18n`, validated by `build.rs`) and its error rewrites,
//! handed to the `flare-admin-http` localizer.
use flare_admin_http::Localizer;
use serde_json::{Value, json};
use std::sync::LazyLock;

static CATALOGS: &str = include_str!(concat!(env!("OUT_DIR"), "/catalogs.json"));
static CONFIG: &str = include_str!("../../../resources/i18n/config.json");

/// `required(..)` field names and their label keys.
const FIELD_LABELS: &[(&str, &str)] = &[
    ("字典名称", "field.dictionaryName"),
    ("字典编码", "field.dictionaryCode"),
    ("字典标签", "field.optionLabel"),
    ("字典值", "field.optionValue"),
    ("分类名称", "field.categoryName"),
    ("分类编码", "field.categoryCode"),
    ("租户 ID", "field.tenantId"),
    ("应用 ID", "field.appId"),
    ("应用名称", "field.applicationName"),
    ("登录标题", "field.loginTitle"),
    ("登录说明", "field.loginDescription"),
];

static LOCALIZER: LazyLock<Localizer> = LazyLock::new(|| {
    let config: Value = serde_json::from_str(CONFIG).expect("language configuration");
    Localizer::new(
        serde_json::from_str(CATALOGS).expect("validated catalogs"),
        config["fallbackLocale"].as_str().expect("fallback locale"),
    )
    .and_then(|localizer| localizer.with_field_labels(FIELD_LABELS))
    .expect("complete catalogs")
    .with_rewrite(plugin_install_conflict)
});

pub fn localizer() -> &'static Localizer {
    &LOCALIZER
}

/// Plugin installation conflicts name the plugin, version or web bundle in their text; keep
/// those facts as parameters of a registered key instead of a generic conflict.
fn plugin_install_conflict(source: &str) -> Option<Value> {
    if let Some(rest) = source.strip_prefix("web bundle ")
        && let Some(rest) = rest.strip_suffix(" has not been approved by the platform review")
        && let Some((bundle, release)) = rest.split_once(" of ")
        && let Some((plugin, version)) = release.rsplit_once('@')
    {
        return Some(json!({"message_key":"error.plugins.webBundleNotApproved",
            "params":{"bundle":bundle,"plugin":plugin,"version":version}}));
    }
    let (plugin, why) = source.strip_prefix("required plugin ")?.split_once(' ')?;
    let key = match why {
        "is installed at an incompatible version" => "error.plugins.dependencyIncompatible",
        "is not in the marketplace" => "error.plugins.dependencyNotListed",
        "has no published compatible version" => "error.plugins.dependencyNoVersion",
        _ => return None,
    };
    Some(json!({"message_key":key,"params":{"plugin":plugin}}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::to_bytes, middleware, routing::get};
    use flare_admin_http::{ApiError, guard::localization::response_language};
    use tower::ServiceExt;

    async fn answer(message: &'static str, language: &str) -> (String, String, Value) {
        let app = Router::new()
            .route(
                "/",
                get(
                    move || async move { ApiError::new(axum::http::StatusCode::CONFLICT, message) },
                ),
            )
            .layer(middleware::from_fn_with_state(
                localizer().clone(),
                response_language,
            ));
        let response = app
            .oneshot(
                axum::http::Request::get("/")
                    .header("accept-language", language)
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 1 << 16).await.unwrap())
                .unwrap();
        (
            body["reason"].as_str().unwrap().to_owned(),
            body["message"].as_str().unwrap().to_owned(),
            body["error"]["params"].clone(),
        )
    }

    #[test]
    fn negotiates_the_template_languages() {
        for (input, expected) in [
            ("en-GB,en;q=0.8", "en-US"),
            ("ja,en;q=0.7", "en-US"),
            ("fr", "zh-CN"),
        ] {
            let mut h = axum::http::HeaderMap::new();
            h.insert("accept-language", input.parse().unwrap());
            assert_eq!(localizer().request_locale(&h), expected);
        }
    }

    #[tokio::test]
    async fn catalog_is_complete_and_uses_stable_keys() {
        assert_eq!(
            answer("error.record.revision", "en-US").await.0,
            "error.record.revision"
        );
        let (key, message, params) = answer("字典名称不能为空且不能超过 64 个字符", "en-US").await;
        assert_eq!(key, "error.field.required");
        assert_eq!(params["max"], "64");
        assert!(!message.contains("字典"), "{message}");
    }

    #[tokio::test]
    async fn plugin_install_conflicts_keep_their_reason() {
        let (key, message, params) = answer(
            "web bundle dashboard of plugin.task@0.1.3 has not been approved by the platform review",
            "en-US",
        )
        .await;
        assert_eq!(key, "error.plugins.webBundleNotApproved");
        assert_eq!(params["bundle"], "dashboard");
        assert_eq!(params["version"], "0.1.3");
        assert!(
            message.contains("dashboard") && message.contains("plugin.task@0.1.3"),
            "{message}"
        );
        let (key, message, _) = answer(
            "required plugin example.wallet is installed at an incompatible version",
            "zh-CN",
        )
        .await;
        assert_eq!(key, "error.plugins.dependencyIncompatible");
        assert!(message.contains("example.wallet"), "{message}");
        assert_eq!(
            answer("error.plugins.alreadyAuthorized", "en-US").await.0,
            "error.plugins.alreadyAuthorized"
        );
        assert_eq!(
            answer("some other conflict", "en-US").await.0,
            "error.http.conflict"
        );
    }

    /// A fault key with no translation loses its key on the way out (the status fallback answers
    /// instead), so every `"error.…"` literal must have text in each full catalog
    /// and resolve through the fallback when a partial catalog omits it.
    #[test]
    fn every_error_key_in_the_sources_is_translated() {
        fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() && path.file_name().is_some_and(|n| n != "target") {
                    sources(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let catalogs: Value = serde_json::from_str(CATALOGS).unwrap();
        let config: Value = serde_json::from_str(CONFIG).unwrap();
        let platform = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        sources(&platform, &mut files);
        let mut missing = std::collections::BTreeSet::new();
        for file in files {
            let source = std::fs::read_to_string(&file).unwrap();
            for piece in source.split("\"error.").skip(1) {
                let Some(end) = piece.find('"') else { continue };
                let rest = &piece[..end];
                if rest.is_empty()
                    || rest.ends_with('.')
                    || !rest
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
                {
                    continue;
                }
                let key = format!("error.{rest}");
                for locale in catalogs.as_object().unwrap().keys() {
                    let translated = if config["languages"][locale]["partial"] == true {
                        localizer().text(locale, &key)
                    } else {
                        catalogs[locale][&key].as_str()
                    };
                    if translated.is_none() {
                        missing.insert(format!("{locale}: {key}"));
                    }
                }
            }
        }
        assert!(missing.is_empty(), "untranslated fault keys: {missing:?}");
    }
}
