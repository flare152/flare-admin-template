//! Stable application failures: no HTTP status, persistence details or translated prose.
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FaultKind {
    Authentication,
    Validation,
    Conflict,
    NotFound,
    Forbidden,
    Unavailable,
    /// A downstream did not answer in time; retrying later may succeed.
    Timeout,
    /// Well-formed, but contradicts state the request cannot change here.
    Unprocessable,
}

#[derive(Clone, Debug, Serialize, thiserror::Error)]
#[error("{message_key}")]
pub struct Fault {
    pub kind: FaultKind,
    pub message_key: &'static str,
    pub params: BTreeMap<String, String>,
}
impl Fault {
    pub fn new(kind: FaultKind, message_key: &'static str) -> Self {
        Self {
            kind,
            message_key,
            params: BTreeMap::new(),
        }
    }
    pub fn validation(key: &'static str) -> Self {
        Self::new(FaultKind::Validation, key)
    }
    /// Only public display parameters; never credentials, SQL or request bodies.
    pub fn param(mut self, key: &str, value: impl ToString) -> Self {
        self.params.insert(key.into(), value.to_string());
        self
    }
}
pub fn string_length(value: &str, field: &str, min: usize, max: usize) -> crate::Result<()> {
    let count = value.chars().count();
    if value.trim().chars().count() < min || count > max {
        return Err(Fault::validation("error.validation.length")
            .param("field", field)
            .param("min", min)
            .param("max", max)
            .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validation_preserves_machine_key_and_public_parameters() {
        let crate::Error::Business(fault) = string_length("  ", "name", 1, 8).unwrap_err() else {
            panic!("expected structured failure")
        };
        assert_eq!(fault.message_key, "error.validation.length");
        assert_eq!(fault.params["field"], "name");
        assert_eq!(fault.params["max"], "8");
        assert!(string_length("界面", "name", 1, 2).is_ok());
        assert!(string_length("abc   ", "name", 0, 4).is_err());
    }
}
