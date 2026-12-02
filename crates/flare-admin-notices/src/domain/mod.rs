pub mod read_repo;
pub mod write_repo;
use flare_admin_kernel::{
    Result,
    fault::{Fault, string_length},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Warning,
    Critical,
}
impl Level {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Critical => "critical",
        }
    }
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "info" => Ok(Self::Info),
            "warning" => Ok(Self::Warning),
            "critical" => Ok(Self::Critical),
            _ => Err(Fault::validation("error.im.announcement.level").into()),
        }
    }
}

/// Who sees the announcement: everyone, or the listed console tenants (platform accounts see
/// every announcement addressed to all).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Audience {
    All(String),
    Tenants(Vec<String>),
}
impl Audience {
    pub fn normalize(self) -> Result<Self> {
        match self {
            Audience::All(s) if s == "*" => Ok(Audience::All("*".into())),
            Audience::All(_) => Err(Fault::validation("error.im.announcement.audience").into()),
            Audience::Tenants(ids) => {
                if ids.is_empty()
                    || ids.len() > 200
                    || ids.iter().any(|id| {
                        id.is_empty() || id.len() > 20 || !id.bytes().all(|b| b.is_ascii_digit())
                    })
                {
                    return Err(Fault::validation("error.im.announcement.audience").into());
                }
                Ok(Audience::Tenants(ids))
            }
        }
    }
    pub fn is_all(&self) -> bool {
        matches!(self, Audience::All(_))
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Announcement {
    pub id: String,
    pub title: String,
    pub body: String,
    pub level: Level,
    pub audience: Audience,
    pub starts_at: Option<i64>,
    pub ends_at: Option<i64>,
    pub is_active: bool,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}
impl Announcement {
    pub fn from_input(id: String, input: NewAnnouncement, actor: &str, now: i64) -> Result<Self> {
        string_length(&input.title, "title", 1, 120)?;
        string_length(&input.body, "body", 0, 4000)?;
        if let (Some(s), Some(e)) = (input.starts_at, input.ends_at)
            && e <= s
        {
            return Err(Fault::validation("error.im.announcement.window").into());
        }
        Ok(Self {
            id,
            title: input.title.trim().to_string(),
            body: input.body.trim().to_string(),
            level: Level::parse(&input.level)?,
            audience: input.audience.normalize()?,
            starts_at: input.starts_at,
            ends_at: input.ends_at,
            is_active: input.is_active,
            created_by: actor.to_string(),
            created_at: now,
            updated_at: now,
        })
    }
}

#[derive(Clone, Debug)]
pub struct NewAnnouncement {
    pub title: String,
    pub body: String,
    pub level: String,
    pub audience: Audience,
    pub starts_at: Option<i64>,
    pub ends_at: Option<i64>,
    pub is_active: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audience_rules() {
        assert!(Audience::All("*".into()).normalize().is_ok());
        assert!(Audience::All("x".into()).normalize().is_err());
        assert!(Audience::Tenants(vec![]).normalize().is_err());
        assert!(Audience::Tenants(vec!["12".into()]).normalize().is_ok());
        assert!(Audience::Tenants(vec!["a".into()]).normalize().is_err());
    }
}
