//! Request reason validated at the access guard. Keep the original HTTP spelling for relay
//! and the normalized text for commands and audit evidence.
use crate::error::ApiError;
use axum::http::HeaderMap;
use flare_admin_kernel::api::fault::Fault;
use flare_admin_kernel::api::stated_reason::stated_reason;

const HEADER: &str = "x-audit-reason";

#[derive(Clone, Default)]
pub struct AuditReason(Option<StatedReason>);

#[derive(Clone)]
struct StatedReason {
    encoded: String,
    text: String,
}

impl AuditReason {
    pub fn from_headers(headers: &HeaderMap, required: bool) -> Result<Self, ApiError> {
        let mut values = headers.get_all(HEADER).iter();
        let encoded = match (values.next(), values.next()) {
            (None, None) if !required => return Ok(Self::default()),
            (Some(value), None) => value.to_str().ok().filter(|raw| raw.len() <= 1536),
            _ => None,
        }
        .ok_or_else(refused)?;
        let decoded = percent_decoded(encoded).ok_or_else(refused)?;
        let text = stated_reason(&decoded).map_err(|_| refused())?.to_owned();
        Ok(Self(Some(StatedReason {
            encoded: encoded.to_owned(),
            text,
        })))
    }

    pub fn text(&self) -> Option<&str> {
        self.0.as_ref().map(|reason| reason.text.as_str())
    }

    /// For commands whose risk depends on the validated input.
    pub fn require(&self) -> Result<&str, ApiError> {
        self.text().ok_or_else(refused)
    }

    /// The validated header exactly as it arrived, for relaying the reason to another service.
    pub fn require_encoded(&self) -> Result<&str, ApiError> {
        self.0
            .as_ref()
            .map(|reason| reason.encoded.as_str())
            .ok_or_else(refused)
    }
}

fn refused() -> ApiError {
    Fault::validation("error.audit.reasonRequired").into()
}

/// `x-audit-reason` travels as `encodeURIComponent` output so that any language fits a header.
fn percent_decoded(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let escape = bytes.get(at + 1..at + 3)?;
            let high = char::from(escape[0]).to_digit(16)?;
            let low = char::from(escape[1]).to_digit(16)?;
            decoded.push(u8::try_from(high * 16 + low).ok()?);
            at += 3;
        } else {
            decoded.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderValue, StatusCode};

    fn headers(values: &[&str]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for value in values {
            map.append(HEADER, HeaderValue::from_str(value).unwrap());
        }
        map
    }

    fn refusal(result: Result<AuditReason, ApiError>) -> String {
        let error = result.err().expect("reason must be refused");
        assert_eq!(error.status, StatusCode::BAD_REQUEST);
        error.message
    }

    #[test]
    fn stated_reason_is_decoded_once_and_bounded() {
        assert_eq!(
            AuditReason::from_headers(&HeaderMap::new(), false)
                .unwrap()
                .text(),
            None
        );
        assert_eq!(
            AuditReason::from_headers(&headers(&["%E5%81%9C%E7%94%A8"]), true)
                .unwrap()
                .text(),
            Some("停用")
        );
        assert_eq!(
            AuditReason::from_headers(&headers(&["%2541"]), true)
                .unwrap()
                .text(),
            Some("%41"),
            "decoded once, not twice"
        );
        assert_eq!(
            AuditReason::from_headers(&headers(&[&"a".repeat(512)]), false)
                .unwrap()
                .text()
                .map(str::len),
            Some(512)
        );
        for refused in [
            headers(&["%E5%81%9C", "%E7%94%A8"]),
            headers(&[&"a".repeat(513)]),
            headers(&[&"%41".repeat(513)]),
            headers(&["%ZZ"]),
            headers(&["%E5%86"]),
            headers(&["%20"]),
        ] {
            assert_eq!(
                refusal(AuditReason::from_headers(&refused, false)),
                "error.audit.reasonRequired"
            );
        }
    }

    #[test]
    fn audit_and_relay_share_one_validated_header() {
        let reason =
            AuditReason::from_headers(&headers(&["%20%E7%81%B0%E5%BA%A6%20%25"]), false).unwrap();
        assert_eq!(reason.text(), Some("灰度 %"));
        assert_eq!(
            reason.require_encoded().unwrap(),
            "%20%E7%81%B0%E5%BA%A6%20%25"
        );
        let none = AuditReason::from_headers(&HeaderMap::new(), false).unwrap();
        assert!(none.require().is_err());
        assert!(none.require_encoded().is_err());
    }

    #[test]
    fn required_refuses_a_missing_reason() {
        assert_eq!(
            refusal(AuditReason::from_headers(&HeaderMap::new(), true)),
            "error.audit.reasonRequired"
        );
        assert_eq!(
            refusal(AuditReason::from_headers(&headers(&["%20"]), true)),
            "error.audit.reasonRequired"
        );
        assert_eq!(
            AuditReason::from_headers(&headers(&["%E8%BF%9D%E8%A7%84"]), true)
                .unwrap()
                .require()
                .unwrap(),
            "违规"
        );
    }
}
