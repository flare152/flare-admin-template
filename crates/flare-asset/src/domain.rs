use flare_kernel::{Error, Result, required};
use serde::Deserialize;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub code: String,
    pub name: String,
    pub location: String,
    pub custodian: String,
    pub description: String,
    pub quantity: i32,
    pub is_active: bool,
}
/// Validated aggregate; the repository cannot receive unchecked transport input.
pub struct Asset(Input);
impl Asset {
    pub fn create(mut input: Input) -> Result<Self> {
        input.code = input.code.trim().to_owned();
        input.name = input.name.trim().to_owned();
        required(&input.code, "编码", 64)?;
        required(&input.name, "名称", 128)?;
        if !input
            .code
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            return Err(Error::bad("编码仅支持字母、数字、下划线和短横线"));
        }
        if input.location.chars().count() > 128 {
            return Err(Error::bad("存放位置不能超过 128 个字符"));
        }
        if input.custodian.chars().count() > 64 {
            return Err(Error::bad("保管人不能超过 64 个字符"));
        }
        if input.description.chars().count() > 500 {
            return Err(Error::bad("备注不能超过 500 个字符"));
        }
        if input.quantity < 0 {
            return Err(Error::bad("资产数量不能为负数"));
        }
        Ok(Self(input))
    }
    pub fn data(&self) -> &Input {
        &self.0
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn input() -> Input {
        Input {
            code: "test".into(),
            name: "测试".into(),
            location: String::new(),
            custodian: String::new(),
            description: String::new(),
            quantity: 0,
            is_active: false,
        }
    }
    #[test]
    fn rejects_empty_and_invalid_codes() {
        let mut value = input();
        value.code = "../unsafe".into();
        assert!(Asset::create(value).is_err());
        let mut value = input();
        value.name = "  ".into();
        assert!(Asset::create(value).is_err());
    }
    #[test]
    fn rejects_negative_quantity() {
        let mut value = input();
        value.quantity = -1;
        assert!(Asset::create(value).is_err());
        let mut value = input();
        value.quantity = 0;
        assert!(Asset::create(value).is_ok());
    }
    #[test]
    fn normalizes_unique_code() {
        let mut value = input();
        value.code = " test ".into();
        assert_eq!(Asset::create(value).unwrap().data().code, "test");
    }
}
