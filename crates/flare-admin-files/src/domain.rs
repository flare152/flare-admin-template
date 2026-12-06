use flare_admin_kernel::{Error, Result, required};
pub const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;
#[derive(Clone, Debug)]
pub struct FileName(String);
impl FileName {
    pub fn new(value: String) -> Result<Self> {
        let v = value.trim();
        required(v, "文件名", 180)?;
        if v == "." || v == ".." || v.chars().any(|c| c.is_control() || matches!(c, '/' | '\\')) {
            return Err(Error::bad("文件名不能包含路径或控制字符"));
        }
        Ok(Self(v.into()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
pub struct FileAsset {
    pub(crate) name: FileName,
    pub(crate) bytes: Vec<u8>,
    pub(crate) sha256: [u8; 32],
}
impl FileAsset {
    pub(crate) fn checksum_hex(&self) -> String {
        format!(
            "{:x}",
            sha2::digest::Output::<sha2::Sha256>::from(self.sha256)
        )
    }

    pub fn upload(name: String, bytes: Vec<u8>) -> Result<Self> {
        if bytes.is_empty() || bytes.len() > MAX_FILE_BYTES {
            return Err(Error::bad("文件须为 1 字节至 10 MB"));
        }
        use sha2::{Digest, Sha256};
        let sha256 = Sha256::digest(&bytes).into();
        Ok(Self {
            name: FileName::new(name)?,
            bytes,
            sha256,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_paths_and_empty_files() {
        for name in ["../a", "a/b", "a\\b", "..", "a\r\nb"] {
            assert!(FileName::new(name.into()).is_err());
        }
        assert!(FileAsset::upload("a".into(), vec![]).is_err());
    }
    #[test]
    fn keeps_unicode_names() {
        assert_eq!(
            FileName::new(" 项目说明.pdf ".into()).unwrap().as_str(),
            "项目说明.pdf"
        );
    }
}
