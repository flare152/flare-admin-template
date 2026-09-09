use flare_kernel::{Error, Result, required};
use serde::{Deserialize, Serialize};
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overrides {
    pub site_name: Option<String>,
    pub login_title: Option<String>,
    pub login_description: Option<String>,
    pub captcha_enabled: Option<bool>,
}
impl Overrides {
    pub fn validate(&self) -> Result<()> {
        for (value, label, max) in [
            (&self.site_name, "应用名称", 64),
            (&self.login_title, "登录标题", 64),
            (&self.login_description, "登录说明", 160),
        ] {
            if let Some(v) = value {
                required(v, label, max)?;
            }
        }
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Effective {
    pub site_name: String,
    pub login_title: String,
    pub login_description: String,
    pub captcha_enabled: bool,
}
impl Default for Effective {
    fn default() -> Self {
        Self {
            site_name: "Flare 管理后台".into(),
            login_title: "登录工作台".into(),
            login_description: "使用你的管理账号，进入专属空间。".into(),
            captcha_enabled: false,
        }
    }
}
impl Effective {
    pub fn overlay(mut self, o: &Overrides) -> Self {
        if let Some(v) = &o.site_name {
            self.site_name = v.clone();
        }
        if let Some(v) = &o.login_title {
            self.login_title = v.clone();
        }
        if let Some(v) = &o.login_description {
            self.login_description = v.clone();
        }
        if let Some(v) = o.captcha_enabled {
            self.captcha_enabled = v;
        }
        self
    }
}
#[derive(Serialize)]
pub struct Snapshot {
    pub overrides: Overrides,
    pub inherited: Effective,
    pub effective: Effective,
    pub revision: i64,
}
pub struct Settings {
    pub(crate) scope: Option<String>,
    pub(crate) values: Overrides,
    pub(crate) revision: i64,
}
impl Settings {
    pub fn new(scope: Option<String>, values: Overrides, revision: i64) -> Result<Self> {
        values.validate()?;
        if let Some(t) = &scope {
            flare_kernel::TenantId::new(t)?;
        }
        if revision < 0 {
            return Err(Error::bad("配置版本无效"));
        }
        Ok(Self {
            scope,
            values,
            revision,
        })
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DomainBinding {
    pub hostname: String,
    pub tenant_id: String,
}
impl DomainBinding {
    pub fn validate(&self) -> Result<()> {
        flare_kernel::TenantId::new(&self.tenant_id)?;
        if self.hostname != normalize_host(&self.hostname)? {
            return Err(Error::bad("域名请使用小写，不含协议、端口或路径"));
        }
        Ok(())
    }
}
pub fn normalize_host(value: &str) -> Result<String> {
    let name = value.trim_end_matches('.').to_ascii_lowercase();
    if name.is_empty()
        || name.len() > 253
        || !name.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(Error::bad("域名无效，请使用 ASCII 域名"));
    }
    Ok(name)
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AppMode {
    Single,
    Multi,
}
#[derive(Clone)]
pub struct Deployment {
    pub mode: AppMode,
    pub default_tenant_code: String,
    pub entry_hosts: Vec<String>,
}
#[derive(Clone)]
pub struct Realm {
    pub tenant_id: String,
    pub tenant_code: String,
    pub dedicated: bool,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_false_overrides_true() {
        let g = Effective::default().overlay(&Overrides {
            captcha_enabled: Some(true),
            ..Default::default()
        });
        assert!(
            !g.overlay(&Overrides {
                captcha_enabled: Some(false),
                ..Default::default()
            })
            .captcha_enabled
        );
    }
    #[test]
    fn rejects_domain_paths() {
        assert!(normalize_host("https://a.example.com/path").is_err());
        assert_eq!(normalize_host("A.Example.com.").unwrap(), "a.example.com");
    }
}
