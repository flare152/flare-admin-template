//! HTTP localization belongs to the composition root, never domain repositories.
use axum::{
    Json,
    body::to_bytes,
    extract::Request,
    http::{HeaderMap, HeaderValue},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::sync::LazyLock;

static CATALOGS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/catalogs.json")))
        .expect("validated catalogs")
});
static CONFIG: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../resources/i18n/config.json"))
        .expect("language configuration")
});
static ALIASES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../resources/i18n/legacy-aliases.json"))
        .expect("legacy aliases")
});
fn fallback() -> &'static str {
    CONFIG["fallbackLocale"].as_str().unwrap()
}
fn translation<'a>(catalogs: &'a Value, locale: &str, default: &str, key: &str) -> Option<&'a str> {
    catalogs[locale][key]
        .as_str()
        .or_else(|| catalogs[default][key].as_str())
}
fn text(locale: &str, key: &str) -> Option<&'static str> {
    translation(&CATALOGS, locale, fallback(), key)
}
fn match_locale<'a>(catalogs: &'a Value, tag: &str) -> Option<&'a str> {
    let entries = catalogs.as_object()?;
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
pub fn request_locale(headers: &HeaderMap) -> &'static str {
    let input = headers
        .get("accept-language")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let mut selected = fallback();
    let mut score = -1.0_f32;
    for part in input.split(',') {
        let mut parts = part.trim().split(';');
        let tag = parts.next().unwrap_or("").trim().to_ascii_lowercase();
        let q = parts
            .find_map(|p| p.trim().strip_prefix("q="))
            .map(|q| q.parse::<f32>().unwrap_or(0.0))
            .unwrap_or(1.0);
        let candidate = if tag == "*" {
            fallback()
        } else {
            let Some(candidate) = match_locale(&CATALOGS, &tag) else {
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
fn error_message(source: &str, status: u16, locale: &str) -> (String, String, Value) {
    if let Some((field, rest)) = source.split_once("不能为空且不能超过 ")
        && let Some(max) = rest.strip_suffix(" 个字符")
        && max.parse::<usize>().is_ok()
    {
        let key = match field {
            "字典名称" => "field.dictionaryName",
            "字典编码" => "field.dictionaryCode",
            "字典标签" => "field.optionLabel",
            "字典值" => "field.optionValue",
            "分类名称" => "field.categoryName",
            "分类编码" => "field.categoryCode",
            "租户 ID" => "field.tenantId",
            "应用名称" => "field.applicationName",
            "登录标题" => "field.loginTitle",
            "登录说明" => "field.loginDescription",
            _ => "field.generic",
        };
        let label = text(locale, key).expect("registered field label");
        return structured_message(
            &json!({"message_key":"error.field.required", "params":{"field":label,"max":max}}),
            locale,
        )
        .unwrap();
    }
    let plain = source.strip_prefix("validation failed: ").unwrap_or(source);
    if let Some(key) = ALIASES[plain].as_str()
        && let Some(result) = structured_message(&json!({"message_key":key}), locale)
    {
        return result;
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
        text(locale, key)
            .expect("required error translation")
            .into(),
        json!({}),
    )
}
/// Resolve registered keys only. Unknown keys use a safe status fallback.
fn structured_message(error: &Value, locale: &str) -> Option<(String, String, Value)> {
    let key = error["message_key"].as_str()?;
    if !key.starts_with("error.") {
        return None;
    }
    let source = text(locale, key)?;
    let params = error["params"].as_object().cloned().unwrap_or_default();
    Some((key.into(), interpolate(source, &params)?, json!(params)))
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
pub async fn response_language(req: Request, next: Next) -> Response {
    let locale = request_locale(req.headers());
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
            structured_message(&body["error"], locale)
                .unwrap_or_else(|| error_message("", parts.status.as_u16(), locale))
        } else {
            error_message(source, parts.status.as_u16(), locale)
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
    response
        .headers_mut()
        .insert("content-language", HeaderValue::from_static(locale));
    response
        .headers_mut()
        .append("vary", HeaderValue::from_static("Accept-Language"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn structured_errors_interpolate_once_and_reject_unknown_keys() {
        let error = json!({"message_key":"error.validation.length","params":{"field":"{max}","min":"1","max":"8"}});
        let (key, message, params) = structured_message(&error, "en-US").unwrap();
        assert_eq!(key, "error.validation.length");
        assert_eq!(message, "{max} must contain between 1 and 8 characters.");
        assert_eq!(params["field"], "{max}");
        assert!(structured_message(&json!({"message_key":"private.sql"}), "en-US").is_none());
        assert!(
            structured_message(&json!({"message_key":"error.validation.length"}), "en-US")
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
        for (input, expected) in [
            ("en-GB,en;q=0.8", "en-US"),
            ("en;q=0,zh;q=0.5", "zh-CN"),
            ("zh;q=0.2,en;q=0.9", "en-US"),
            ("fr", "zh-CN"),
            ("en;q=oops", "zh-CN"),
        ] {
            let mut h = HeaderMap::new();
            h.insert("accept-language", input.parse().unwrap());
            assert_eq!(request_locale(&h), expected);
        }
    }
    #[test]
    fn additional_language_and_fallback_are_data_driven() {
        let catalogs = json!({"zh-CN":{"key":"默认"},"fr-FR":{"key":"Bonjour"},"en-US":{}});
        assert_eq!(match_locale(&catalogs, "fr-CA"), Some("fr-FR"));
        assert_eq!(
            translation(&catalogs, "fr-FR", "zh-CN", "key"),
            Some("Bonjour")
        );
        assert_eq!(
            translation(&catalogs, "en-US", "zh-CN", "key"),
            Some("默认")
        );
    }
    #[test]
    fn catalog_is_complete_and_uses_stable_keys() {
        for key in ALIASES.as_object().unwrap().values() {
            assert!(text(fallback(), key.as_str().unwrap()).is_some());
        }
        assert_eq!(
            error_message("资产数量不能为负数", 400, "en-US").0,
            "error.asset.quantity"
        );
        assert!(
            error_message("unknown validation", 422, "zh-CN")
                .1
                .contains("参数")
        );
    }
}
