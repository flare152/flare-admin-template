//! Request bodies of the announcements routes (wire DTOs, layout §3 C4) and their commands.
#![allow(unused_imports)]
use flare_admin_notices::api::{Audience, NewAnnouncement};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

fn info() -> String {
    "info".into()
}

fn everyone() -> Audience {
    Audience::All("*".into())
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnouncementInput {
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default = "info")]
    pub level: String,
    #[serde(default = "everyone")]
    pub audience: Audience,
    #[serde(default)]
    pub starts_at: Option<i64>,
    #[serde(default)]
    pub ends_at: Option<i64>,
    #[serde(default = "yes")]
    pub is_active: bool,
}

impl From<AnnouncementInput> for NewAnnouncement {
    fn from(v: AnnouncementInput) -> Self {
        Self {
            title: v.title,
            body: v.body,
            level: v.level,
            audience: v.audience,
            starts_at: v.starts_at,
            ends_at: v.ends_at,
            is_active: v.is_active,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deserializes_minimal_bodies() {
        for body in [
            r#"{"title":"","body":"x"}"#,
            r#"{"title":"t","audience":"nope"}"#,
            r#"{"title":"t","starts_at":10,"ends_at":5}"#,
            r#"{"title":"维护通知","body":"今晚 02:00 升级","level":"warning"}"#,
            r#"{"title":"B","body":"x","audience":["12"]}"#,
        ] {
            let r: std::result::Result<AnnouncementInput, _> = serde_json::from_str(body);
            assert!(r.is_ok(), "{body}: {:?}", r.err());
        }
    }
}
