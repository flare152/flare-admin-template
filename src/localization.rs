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

static ERRORS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../resources/i18n/errors.json"))
        .expect("validated error catalog")
});
pub fn request_locale(headers: &HeaderMap) -> &'static str {
    let input = headers
        .get("accept-language")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let mut selected = "zh-CN";
    let mut score = -1.0_f32;
    for part in input.split(',') {
        let mut parts = part.trim().split(';');
        let tag = parts.next().unwrap_or("").trim().to_ascii_lowercase();
        let q = parts
            .find_map(|p| p.trim().strip_prefix("q="))
            .map(|q| q.parse::<f32>().unwrap_or(0.0))
            .unwrap_or(1.0);
        let candidate = match tag.split('-').next().unwrap_or("") {
            "en" => "en-US",
            "zh" | "*" => "zh-CN",
            _ => continue,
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
        let label = match (locale, field) {
            ("en-US", "字典名称") => "Dictionary name",
            ("en-US", "字典编码") => "Dictionary code",
            ("en-US", "字典标签") => "Option label",
            ("en-US", "字典值") => "Option value",
            ("en-US", "分类名称") => "Category name",
            ("en-US", "分类编码") => "Category code",
            ("en-US", "租户 ID") => "Tenant ID",
            ("en-US", "应用名称") => "Application name",
            ("en-US", "登录标题") => "Sign-in title",
            ("en-US", "登录说明") => "Sign-in description",
            ("en-US", _) => "Field",
            _ => field,
        };
        let message = if locale == "en-US" {
            format!("{label} is required and must not exceed {max} characters.")
        } else {
            format!("{label}不能为空且不能超过 {max} 个字符")
        };
        return (
            "error.field.required".into(),
            message,
            json!({"field":label,"max":max}),
        );
    }
    let plain = source.strip_prefix("validation failed: ").unwrap_or(source);
    if let Some(entry) = ERRORS
        .iter()
        .find(|entry| entry["source"].as_str() == Some(plain))
    {
        return (
            entry["key"].as_str().unwrap().into(),
            entry[locale].as_str().unwrap().into(),
            json!({}),
        );
    }
    let (key, zh, en) = match status {
        401 => (
            "error.http.unauthorized",
            "登录已失效，请重新登录",
            "Your session has expired. Please sign in again.",
        ),
        403 => ("error.http.forbidden", "没有访问权限", "Access denied."),
        404 => (
            "error.http.missing",
            "记录或接口不存在",
            "The record or endpoint does not exist.",
        ),
        409 => (
            "error.http.conflict",
            "数据冲突，请刷新后重试",
            "Data conflict. Refresh and try again.",
        ),
        413 => (
            "error.http.large",
            "请求内容过大",
            "The request is too large.",
        ),
        429 => (
            "error.http.rate",
            "请求过于频繁，请稍后重试",
            "Too many requests. Please try again later.",
        ),
        500..=599 => (
            "error.http.unavailable",
            "服务暂不可用，请稍后重试",
            "The service is temporarily unavailable. Please try again later.",
        ),
        _ => (
            "error.http.invalid",
            "请求参数无效，请检查必填项及字段格式",
            "Invalid request. Check required fields and their formats.",
        ),
    };
    (
        key.into(),
        if locale == "en-US" { en } else { zh }.into(),
        json!({}),
    )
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
        let (key, message, params) = error_message(source, parts.status.as_u16(), locale);
        body["code"] = json!(parts.status.as_u16());
        body["data"] = Value::Null;
        body["message"] = json!(message);
        body["reason"] = json!(key);
        body["error"] = json!({"message_key":key,"error_code":parts.status.as_u16(),"category":"request","params":params,"timestamp":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64});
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
    fn catalog_is_complete_and_uses_stable_keys() {
        let mut keys = std::collections::HashSet::new();
        for item in ERRORS.iter() {
            assert!(keys.insert(item["key"].as_str().unwrap()));
            for locale in ["zh-CN", "en-US"] {
                assert!(!item[locale].as_str().unwrap().is_empty());
            }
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
