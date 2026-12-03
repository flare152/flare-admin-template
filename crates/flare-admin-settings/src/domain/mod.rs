pub mod read_repo;
pub mod write_repo;
use flare_admin_kernel::localization::{Translations, validate_translations};
use flare_admin_kernel::{Error, Result, required};
use serde::{Deserialize, Serialize};
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overrides {
    pub site_name: Option<String>,
    pub login_title: Option<String>,
    pub login_description: Option<String>,
    pub captcha_enabled: Option<bool>,
    #[serde(default)]
    pub site_name_i18n: Option<Translations>,
    #[serde(default)]
    pub login_title_i18n: Option<Translations>,
    #[serde(default)]
    pub login_description_i18n: Option<Translations>,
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
        for (translations, max) in [
            (&self.site_name_i18n, 64),
            (&self.login_title_i18n, 64),
            (&self.login_description_i18n, 160),
        ] {
            if let Some(values) = translations {
                validate_translations(values, max)?;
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
    pub site_name_i18n: Translations,
    pub login_title_i18n: Translations,
    pub login_description_i18n: Translations,
}
/// What an empty store returns: the host's product name and sign-in text, supplied by the host
/// when it builds the settings context. Stored overrides apply on top.
#[derive(Clone)]
pub struct SettingsDefaults {
    pub site_name: String,
    pub site_name_i18n: Translations,
    pub login_title: String,
    pub login_title_i18n: Translations,
    pub login_description: String,
    pub login_description_i18n: Translations,
    pub captcha_enabled: bool,
}
impl From<SettingsDefaults> for Effective {
    fn from(d: SettingsDefaults) -> Self {
        Self {
            site_name: d.site_name,
            login_title: d.login_title,
            login_description: d.login_description,
            captcha_enabled: d.captcha_enabled,
            site_name_i18n: d.site_name_i18n,
            login_title_i18n: d.login_title_i18n,
            login_description_i18n: d.login_description_i18n,
        }
    }
}
impl Effective {
    pub fn overlay(mut self, o: &Overrides) -> Self {
        if let Some(v) = &o.site_name {
            self.site_name = v.clone();
            self.site_name_i18n.clear();
        }
        if let Some(v) = &o.login_title {
            self.login_title = v.clone();
            self.login_title_i18n.clear();
        }
        if let Some(v) = &o.login_description {
            self.login_description = v.clone();
            self.login_description_i18n.clear();
        }
        if let Some(v) = o.captcha_enabled {
            self.captcha_enabled = v;
        }
        if let Some(v) = &o.site_name_i18n {
            self.site_name_i18n = v.clone();
        }
        if let Some(v) = &o.login_title_i18n {
            self.login_title_i18n = v.clone();
        }
        if let Some(v) = &o.login_description_i18n {
            self.login_description_i18n = v.clone();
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
            flare_admin_kernel::TenantId::new(t)?;
        }
        if revision < 0 {
            return Err(Error::bad("error.settings.revision"));
        }
        Ok(Self {
            scope,
            values,
            revision,
        })
    }
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) fn defaults() -> SettingsDefaults {
        SettingsDefaults {
            site_name: "Host Console".into(),
            site_name_i18n: Translations::from([("zh-CN".into(), "宿主控制台".into())]),
            login_title: "Sign in".into(),
            login_title_i18n: Translations::new(),
            login_description: "Welcome".into(),
            login_description_i18n: Translations::new(),
            captcha_enabled: false,
        }
    }
    #[test]
    fn branding_translations_follow_scope_and_custom_text() {
        let defaults = Effective::from(SettingsDefaults {
            login_title_i18n: Translations::from([(
                "en-US".into(),
                "Sign in to your workspace".into(),
            )]),
            ..defaults()
        });
        assert_eq!(
            defaults.login_title_i18n["en-US"],
            "Sign in to your workspace"
        );
        let tenant = defaults.overlay(&Overrides {
            login_title: Some("租户入口".into()),
            ..Default::default()
        });
        assert!(tenant.login_title_i18n.is_empty());
        let tenant = tenant.overlay(&Overrides {
            login_title_i18n: Some(Translations::from([(
                "en-US".into(),
                "Tenant sign-in".into(),
            )])),
            ..Default::default()
        });
        assert_eq!(tenant.login_title_i18n["en-US"], "Tenant sign-in");
        assert_eq!(tenant.login_title, "租户入口");
    }
    #[test]
    fn explicit_false_overrides_true() {
        let g = Effective::from(defaults()).overlay(&Overrides {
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
}
