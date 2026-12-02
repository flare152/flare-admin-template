use flare_admin_kernel::{Result, fault::{Fault, string_length}};
use serde::Deserialize;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub code: String,
    pub name: String,
@@input_fields@@
}
/// Validated aggregate; the repository cannot receive unchecked transport input.
pub struct @@Entity@@(Input);
impl @@Entity@@ {
    pub fn create(mut input: Input) -> Result<Self> {
        input.code = input.code.trim().to_owned();
        input.name = input.name.trim().to_owned();
        string_length(&input.code, "code", 1, 64)?;
        string_length(&input.name, "name", 1, 128)?;
        if !input.code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-') {
            return Err(Fault::validation("error.validation.code").into());
        }
@@validation@@
        Ok(Self(input))
    }
    pub fn data(&self) -> &Input { &self.0 }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn input() -> Input { Input { code: "test".into(), name: "测试".into(), @@rust_defaults@@ } }
    #[test]
    fn rejects_empty_and_invalid_codes() {
        let mut value=input(); value.code="../unsafe".into(); assert!(@@Entity@@::create(value).is_err());
        let mut value=input(); value.name="  ".into(); assert!(@@Entity@@::create(value).is_err());
    }
    #[test]
    fn normalizes_unique_code() { let mut value=input(); value.code=" test ".into(); assert_eq!(@@Entity@@::create(value).unwrap().data().code,"test"); }
}
