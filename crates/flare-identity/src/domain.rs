use flare_kernel::{Error, Result, required};
#[derive(Clone, Debug)]
pub struct Actor {
    pub id: String,
    pub name: String,
    pub tenant_id: Option<String>,
    pub role: String,
}
impl Actor {
    pub fn tenant(&self) -> Result<&str> {
        self.tenant_id
            .as_deref()
            .ok_or_else(|| Error::bad("请使用租户账号管理租户业务数据"))
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Login {
    pub username: String,
    pub password: String,
    #[serde(skip)]
    pub tenant_code: Option<String>,
    #[serde(default)]
    pub platform: bool,
    pub captcha_id: Option<String>,
    pub captcha_answer: Option<String>,
}
impl Login {
    pub fn validate(&self) -> Result<()> {
        required(&self.username, "用户名", 128)?;
        required(&self.password, "密码", 256)
    }
    pub fn throttle_key(&self) -> String {
        format!(
            "{}:{}",
            self.tenant_code
                .as_deref()
                .unwrap_or("")
                .trim()
                .to_lowercase(),
            self.username.trim().to_lowercase()
        )
    }
}
#[derive(serde::Deserialize)]
pub struct Profile {
    pub display_name: String,
    pub avatar: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub password: Option<String>,
}
impl Profile {
    pub fn validate(&self) -> Result<()> {
        required(&self.display_name, "姓名", 128)?;
        if let Some(p) = &self.password
            && !p.is_empty()
            && !(12..=256).contains(&p.len())
        {
            return Err(Error::bad("密码长度须为 12–256 字节"));
        }
        Ok(())
    }
}
pub struct Claims {
    pub id: String,
    pub role: String,
    pub tenant_id: Option<String>,
}
pub fn validate_identity(actor: &Actor, claims: &Claims) -> Result<()> {
    if actor.id != claims.id
        || actor.tenant_id != claims.tenant_id
        || (actor.tenant_id.is_none() && claims.role != "super_admin")
    {
        return Err(Error::Unauthorized);
    }
    Ok(())
}

pub struct LoginPolicy {
    pub tenant_id: Option<String>,
    pub tenant_code: Option<String>,
    pub captcha_enabled: bool,
}
impl LoginPolicy {
    pub fn scope(&self) -> &str {
        self.tenant_id.as_deref().unwrap_or("global")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_moved_tenant_and_invalid_platform_claim() {
        let a = Actor {
            id: "1".into(),
            name: "admin".into(),
            tenant_id: Some("2".into()),
            role: "admin".into(),
        };
        let c = Claims {
            id: "1".into(),
            role: "admin".into(),
            tenant_id: Some("3".into()),
        };
        assert!(validate_identity(&a, &c).is_err());
        let a = Actor {
            tenant_id: None,
            ..a
        };
        let c = Claims {
            tenant_id: None,
            ..c
        };
        assert!(validate_identity(&a, &c).is_err());
    }
}
