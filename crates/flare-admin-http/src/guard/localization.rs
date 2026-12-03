//! Response localization: error answers (guard and extractor refusals included) become the
//! envelope `{code, data: null, message, reason, error}` in the caller's language. The host owns
//! the catalogs; this module only negotiates and resolves registered keys.
use axum::{
    Json,
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::sync::Arc;

/// Keys the localizer itself answers with; the fallback catalog must translate each.
pub const REQUIRED_KEYS: &[&str] = &[
    "error.field.required",
    "field.generic",
    "error.http.unauthorized",
    "error.http.forbidden",
    "error.http.missing",
    "error.http.conflict",
    "error.http.large",
    "error.http.rate",
    "error.http.unavailable",
    "error.http.invalid",
];

/// A host rule that turns an untranslated error text into `{"message_key", "params"}`, keeping
/// facts the text names as parameters of a registered key.
pub type Rewrite = fn(&str) -> Option<Value>;

/// The host's catalogs, its fallback language and its error rewrites. Cheap to clone.
#[derive(Clone)]
pub struct Localizer(Arc<Catalogs>);

#[derive(Clone)]
struct Catalogs {
    catalogs: Value,
    fallback: String,
    fields: &'static [(&'static str, &'static str)],
    rewrites: Vec<Rewrite>,
}

impl Localizer {
    /// `catalogs` is `{"<locale>": {"<key>": "<text>"}}`; `fallback` answers keys and languages
    /// the others miss and must translate every [`REQUIRED_KEYS`] entry.
    pub fn new(catalogs: Value, fallback: &str) -> anyhow::Result<Self> {
        let locales = catalogs
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("localization catalogs must be an object"))?;
        for (tag, catalog) in locales {
            anyhow::ensure!(
                !tag.is_empty() && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
                "invalid locale tag {tag:?}"
            );
            anyhow::ensure!(
                catalog
                    .as_object()
                    .is_some_and(|keys| keys.values().all(Value::is_string)),
                "catalog {tag} must map keys to texts"
            );
        }
        let missing: Vec<_> = REQUIRED_KEYS
            .iter()
            .filter(|key| !catalogs[fallback][**key].is_string())
            .collect();
        anyhow::ensure!(
            locales.contains_key(fallback) && missing.is_empty(),
            "fallback catalog {fallback} misses {missing:?}"
        );
        Ok(Self(Arc::new(Catalogs {
            catalogs,
            fallback: fallback.to_owned(),
            fields: &[],
            rewrites: Vec::new(),
        })))
    }

    /// Labels for `required(..)` field names (`(name, label key)`); others read `field.generic`.
    pub fn with_field_labels(
        self,
        fields: &'static [(&'static str, &'static str)],
    ) -> anyhow::Result<Self> {
        let mut inner = Arc::unwrap_or_clone(self.0);
        for (_, key) in fields {
            anyhow::ensure!(
                inner.catalogs[&inner.fallback][*key].is_string(),
                "field label {key} is not translated"
            );
        }
        inner.fields = fields;
        Ok(Self(Arc::new(inner)))
    }

    /// Rewrites run, in order, on error texts that are not a registered key.
    pub fn with_rewrite(self, rewrite: Rewrite) -> Self {
        let mut inner = Arc::unwrap_or_clone(self.0);
        inner.rewrites.push(rewrite);
        Self(Arc::new(inner))
    }

    fn fallback(&self) -> &str {
        &self.0.fallback
    }

    /// The text of `key` in `locale`, else in the fallback language.
    pub fn text(&self, locale: &str, key: &str) -> Option<&str> {
        let catalogs = &self.0.catalogs;
        catalogs[locale][key]
            .as_str()
            .or_else(|| catalogs[self.fallback()][key].as_str())
    }

    fn match_locale(&self, tag: &str) -> Option<&str> {
        let entries = self.0.catalogs.as_object()?;
        entries
            .keys()
            .find(|key| key.eq_ignore_ascii_case(tag))
            .or_else(|| {
                entries.keys().find(|key| {
                    key.split('-')
                        .next()
                        .unwrap()
                        .eq_ignore_ascii_case(tag.split('-').next().unwrap_or(""))
                })
            })
            .map(String::as_str)
    }

    /// The `Accept-Language` choice among the catalogs, by quality; the fallback otherwise.
    pub fn request_locale(&self, headers: &HeaderMap) -> &str {
        let input = headers
            .get("accept-language")
            .and_then(|h| h.to_str().ok())
            .unwrap_or("");
        let mut selected = self.fallback();
        let mut score = -1.0_f32;
        for part in input.split(',') {
            let mut parts = part.trim().split(';');
            let tag = parts.next().unwrap_or("").trim().to_ascii_lowercase();
            let q = parts
                .find_map(|p| p.trim().strip_prefix("q="))
                .map(|q| q.parse::<f32>().unwrap_or(0.0))
                .unwrap_or(1.0);
            let candidate = if tag == "*" {
                self.fallback()
            } else {
                let Some(candidate) = self.match_locale(&tag) else {
                    continue;
                };
                candidate
            };
            if q > 0.0 && q <= 1.0 && q > score {
                selected = candidate;
                score = q;
            }
        }
        selected
    }

    fn error_message(&self, source: &str, status: u16, locale: &str) -> (String, String, Value) {
        if let Some((field, rest)) = source.split_once("不能为空且不能超过 ")
            && let Some(max) = rest.strip_suffix(" 个字符")
            && max.parse::<usize>().is_ok()
        {
            let key = self
                .0
                .fields
                .iter()
                .find(|(name, _)| *name == field)
                .map_or("field.generic", |(_, key)| *key);
            let label = self.text(locale, key).expect("registered field label");
            return self
                .structured_message(
                    &json!({"message_key":"error.field.required", "params":{"field":label,"max":max}}),
                    locale,
                )
                .expect("required field message");
        }
        let plain = source.strip_prefix("validation failed: ").unwrap_or(source);
        if self.text(self.fallback(), plain).is_some()
            && let Some(result) = self.structured_message(&json!({"message_key":plain}), locale)
        {
            return result;
        }
        for rewrite in &self.0.rewrites {
            if let Some(error) = rewrite(plain)
                && let Some(result) = self.structured_message(&error, locale)
            {
                return result;
            }
        }
        if !plain.is_empty() {
            // The reason is otherwise lost to the caller; keep it for the operator.
            tracing::warn!(
                status,
                source = plain,
                "untranslated error text answered with the generic status message"
            );
        }
        let key = match status {
            401 => "error.http.unauthorized",
            403 => "error.http.forbidden",
            404 => "error.http.missing",
            409 => "error.http.conflict",
            413 => "error.http.large",
            429 => "error.http.rate",
            500..=599 => "error.http.unavailable",
            _ => "error.http.invalid",
        };
        (
            key.into(),
            self.text(locale, key)
                .expect("required error translation")
                .into(),
            json!({}),
        )
    }

    /// Resolve registered keys only. Unknown keys use a safe status fallback.
    fn structured_message(&self, error: &Value, locale: &str) -> Option<(String, String, Value)> {
        let key = error["message_key"].as_str()?;
        if !key.starts_with("error.") {
            return None;
        }
        let source = self.text(locale, key)?;
        let params = error["params"].as_object().cloned().unwrap_or_default();
        Some((key.into(), interpolate(source, &params)?, json!(params)))
    }
}

/// Only named placeholders are interpreted, matching the frontend catalog syntax.
fn interpolate(source: &str, params: &serde_json::Map<String, Value>) -> Option<String> {
    let mut message = String::new();
    let mut rest = source;
    while let Some(start) = rest.find('{') {
        message.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        if let Some(end) = tail.find('}') {
            let name = &tail[..end];
            if name.starts_with(|c: char| c.is_ascii_alphabetic())
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                message.push_str(params.get(name)?.as_str()?);
                rest = &tail[end + 1..];
                continue;
            }
        }
        message.push('{');
        rest = tail;
    }
    message.push_str(rest);
    Some(message)
}

fn category(status: u16) -> &'static str {
    match status {
        401 => "authentication",
        403 => "authorization",
        404 => "not_found",
        409 => "conflict",
        429 => "rate_limit",
        500..=599 => "server",
        _ => "validation",
    }
}

/// The outermost layer of the Management router: `middleware::from_fn_with_state(localizer,
/// response_language)`.
pub async fn response_language(
    State(localizer): State<Localizer>,
    req: Request,
    next: Next,
) -> Response {
    let locale = localizer.request_locale(req.headers()).to_owned();
    let response = next.run(req).await;
    let mut response = if response.status().is_client_error() || response.status().is_server_error()
    {
        let (mut parts, body) = response.into_parts();
        let bytes = to_bytes(body, 1024 * 1024).await.unwrap_or_default();
        let mut body: Value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}));
        if !body.is_object() {
            body = json!({});
        }
        let source = body["message"]
            .as_str()
            .or_else(|| body["reason"].as_str())
            .unwrap_or("");
        let (key, message, params) = if body["error"]["message_key"].is_string() {
            localizer
                .structured_message(&body["error"], &locale)
                .unwrap_or_else(|| localizer.error_message("", parts.status.as_u16(), &locale))
        } else {
            localizer.error_message(source, parts.status.as_u16(), &locale)
        };
        body["code"] = json!(parts.status.as_u16());
        body["data"] = Value::Null;
        body["message"] = json!(message);
        body["reason"] = json!(key);
        body["error"] = json!({"message_key":key,"error_code":parts.status.as_u16(),"business_code":key,"category":category(parts.status.as_u16()),"request_id":parts.headers.get("x-request-id").and_then(|v|v.to_str().ok()),"params":params,"timestamp":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64});
        let mut result = Json(body).into_response();
        parts.headers.remove("content-length");
        parts.headers.remove("content-type");
        *result.status_mut() = parts.status;
        result.headers_mut().extend(parts.headers);
        result
    } else {
        response
    };
    response.headers_mut().insert(
        "content-language",
        HeaderValue::from_str(&locale).expect("validated locale tag"),
    );
    response
        .headers_mut()
        .append("vary", HeaderValue::from_static("Accept-Language"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn localizer() -> Localizer {
        let mut zh = serde_json::Map::new();
        let mut en = serde_json::Map::new();
        for key in REQUIRED_KEYS {
            zh.insert((*key).into(), json!(format!("参数 {key}")));
            en.insert((*key).into(), json!(format!("text {key}")));
        }
        zh.insert(
            "error.field.required".into(),
            json!("{field}不能超过 {max}"),
        );
        en.insert(
            "error.validation.length".into(),
            json!("{field} must contain between {min} and {max} characters."),
        );
        en.insert("error.record.revision".into(), json!("stale"));
        zh.insert("error.record.revision".into(), json!("已过期"));
        en.insert("field.name".into(), json!("Name"));
        zh.insert("field.name".into(), json!("名称"));
        Localizer::new(json!({"zh-CN": zh, "en-US": en}), "zh-CN")
            .unwrap()
            .with_field_labels(&[("名称", "field.name")])
            .unwrap()
            .with_rewrite(|source| {
                let field = source.strip_suffix(" is too long")?;
                Some(json!({"message_key":"error.validation.length",
                    "params":{"field":field,"min":"1","max":"8"}}))
            })
    }

    #[test]
    fn structured_errors_interpolate_once_and_reject_unknown_keys() {
        let l = localizer();
        let error = json!({"message_key":"error.validation.length","params":{"field":"{max}","min":"1","max":"8"}});
        let (key, message, params) = l.structured_message(&error, "en-US").unwrap();
        assert_eq!(key, "error.validation.length");
        assert_eq!(message, "{max} must contain between 1 and 8 characters.");
        assert_eq!(params["field"], "{max}");
        assert!(
            l.structured_message(&json!({"message_key":"private.sql"}), "en-US")
                .is_none()
        );
        assert!(
            l.structured_message(&json!({"message_key":"error.validation.length"}), "en-US")
                .is_none()
        );
        assert_eq!(category(409), "conflict");
        assert_eq!(
            interpolate("JSON {\"dept\":\"ops\"} @ | {", &serde_json::Map::new()).unwrap(),
            "JSON {\"dept\":\"ops\"} @ | {"
        );
    }

    #[test]
    fn negotiates_languages_and_quality() {
        let l = localizer();
        for (input, expected) in [
            ("en-GB,en;q=0.8", "en-US"),
            ("en;q=0,zh;q=0.5", "zh-CN"),
            ("zh;q=0.2,en;q=0.9", "en-US"),
            ("ja,en;q=0.7", "en-US"),
            ("fr", "zh-CN"),
            ("en;q=oops", "zh-CN"),
        ] {
            let mut h = HeaderMap::new();
            h.insert("accept-language", input.parse().unwrap());
            assert_eq!(l.request_locale(&h), expected);
        }
    }

    #[test]
    fn additional_language_and_fallback_are_data_driven() {
        let mut catalogs = json!({"zh-CN":{"key":"默认"},"fr-FR":{"key":"Bonjour"},"en-US":{}});
        for key in REQUIRED_KEYS {
            catalogs["zh-CN"][*key] = json!("x");
        }
        let l = Localizer::new(catalogs, "zh-CN").unwrap();
        assert_eq!(l.match_locale("fr-CA"), Some("fr-FR"));
        assert_eq!(l.text("fr-FR", "key"), Some("Bonjour"));
        assert_eq!(l.text("en-US", "key"), Some("默认"));
    }

    #[test]
    fn catalogs_must_cover_the_keys_the_localizer_answers_with() {
        assert!(Localizer::new(json!({"zh-CN":{}}), "zh-CN").is_err());
        assert!(Localizer::new(json!({"en-US":{}}), "zh-CN").is_err());
        assert!(Localizer::new(json!(["zh-CN"]), "zh-CN").is_err());
        assert!(Localizer::new(json!({"zh CN":{}}), "zh CN").is_err());
        assert!(
            localizer()
                .with_field_labels(&[("x", "field.unknown")])
                .is_err()
        );
    }

    #[test]
    fn registered_keys_field_labels_and_rewrites_keep_their_reason() {
        let l = localizer();
        assert_eq!(
            l.error_message("error.record.revision", 400, "en-US").0,
            "error.record.revision"
        );
        let (key, message, params) =
            l.error_message("名称不能为空且不能超过 8 个字符", 400, "zh-CN");
        assert_eq!(key, "error.field.required");
        assert_eq!(message, "名称不能超过 8");
        assert_eq!(params["max"], "8");
        let (_, message, _) = l.error_message("别的不能为空且不能超过 8 个字符", 400, "zh-CN");
        assert_eq!(message, "参数 field.generic不能超过 8");
        let (key, message, _) = l.error_message("code is too long", 400, "en-US");
        assert_eq!(key, "error.validation.length");
        assert_eq!(message, "code must contain between 1 and 8 characters.");
        assert_eq!(
            l.error_message("some other conflict", 409, "en-US").0,
            "error.http.conflict"
        );
        assert!(
            l.error_message("unknown validation", 422, "zh-CN")
                .1
                .contains("参数")
        );
    }

    #[tokio::test]
    async fn error_answers_become_the_localized_envelope() {
        use axum::{Router, middleware, routing::get};
        use tower::ServiceExt;
        let app = Router::new()
            .route(
                "/conflict",
                get(|| async {
                    crate::error::ApiError::new(
                        axum::http::StatusCode::CONFLICT,
                        "code is too long",
                    )
                }),
            )
            .route("/ok", get(|| async { "ok" }))
            .layer(middleware::from_fn_with_state(
                localizer(),
                response_language,
            ));
        let request = |uri: &str| {
            axum::http::Request::get(uri)
                .header("accept-language", "en")
                .body(axum::body::Body::empty())
                .unwrap()
        };
        let response = app.clone().oneshot(request("/conflict")).await.unwrap();
        assert_eq!(response.status(), 409);
        assert_eq!(response.headers()["content-language"], "en-US");
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 1 << 16).await.unwrap())
                .unwrap();
        assert_eq!(body["reason"], "error.validation.length");
        assert_eq!(
            body["message"],
            "code must contain between 1 and 8 characters."
        );
        assert_eq!(body["error"]["category"], "conflict");
        let response = app.oneshot(request("/ok")).await.unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["vary"], "Accept-Language");
    }
}
