//! Explicit operator-owned designation, not a username exception or a grant.
use flare_admin_kernel::{Error, Result};
use std::collections::BTreeSet;

#[derive(Clone, Default)]
pub struct Policy(BTreeSet<String>);
impl Policy {
    /// JSON array of exact persistent employee IDs, at most eight. An absent
    /// configuration designates nobody; malformed configuration fails startup.
    pub fn parse(raw: &str) -> Result<Self> {
        if raw.len() > 2048 {
            return Err(Error::bad("invalid break-glass designation"));
        }
        let ids: Vec<String> =
            serde_json::from_str(raw).map_err(|_| Error::bad("invalid break-glass designation"))?;
        if ids.len() > 8
            || ids.iter().any(|id| {
                id.is_empty()
                    || id.len() > 128
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
        {
            return Err(Error::bad("invalid break-glass designation"));
        }
        let unique: BTreeSet<_> = ids.iter().cloned().collect();
        if unique.len() != ids.len() {
            return Err(Error::bad("duplicate break-glass designation"));
        }
        Ok(Self(unique))
    }
    pub fn contains(&self, subject: &str) -> bool {
        self.0.contains(subject)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn designation_is_exact_bounded_and_never_an_authority() {
        assert!(!Policy::default().contains("platform_admin"));
        let p = Policy::parse(r#"["employee-1"]"#).unwrap();
        assert!(p.contains("employee-1"));
        assert!(!p.contains("employee-10"));
        for raw in [
            r#"["a","a"]"#,
            r#"["*"]"#,
            r#"[" a"]"#,
            r#"{"a":true}"#,
            r#"[""]"#,
        ] {
            assert!(Policy::parse(raw).is_err());
        }
    }
}
