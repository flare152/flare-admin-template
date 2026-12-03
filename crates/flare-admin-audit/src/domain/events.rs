//! Typed management evidence. Never accept request bodies or opaque payloads.
use flare_admin_kernel::{Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EventActor {
    pub id: String,
    pub tenant_id: Option<String>,
    pub credential: String,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "event", deny_unknown_fields)]
pub enum Event {
    #[serde(rename = "flare.audit.break_glass_login.v1")]
    BreakGlassLogin {
        request_id: String,
        at_ms: i64,
        scope: String,
        actor_id: String,
        session_id: String,
        severity: String,
    },
    /// A leased background delivery, not a staff action, API Key or fake scheduler job.
    #[serde(rename = "flare.audit.staff_mail_delivery.v1")]
    StaffMailDelivery {
        request_id: String,
        at_ms: i64,
        scope: String,
        delivery_id: String,
        attempt_id: String,
        tenant_id: Option<String>,
        action: String,
    },
    #[serde(rename = "flare.audit.job_started.v1")]
    JobStarted {
        request_id: String,
        at_ms: i64,
        scope: String,
        job_id: String,
        run_id: String,
        handler: String,
        tenant_id: Option<String>,
    },
    #[serde(rename = "flare.audit.job_finished.v1")]
    JobFinished {
        request_id: String,
        at_ms: i64,
        scope: String,
        job_id: String,
        run_id: String,
        handler: String,
        tenant_id: Option<String>,
        outcome: String,
    },
    #[serde(rename = "flare.audit.job_effect.v1")]
    JobEffect {
        request_id: String,
        at_ms: i64,
        scope: String,
        job_id: String,
        run_id: String,
        handler: String,
        tenant_id: Option<String>,
        aggregate: String,
        aggregate_id: String,
        action: String,
        outcome: String,
    },
    #[serde(rename = "flare.audit.request.v1")]
    Request {
        request_id: String,
        at_ms: i64,
        scope: String,
        method: String,
        path: String,
        permission: Option<String>,
        actor: Option<EventActor>,
        client_ip: String,
        idempotency_key: Option<String>,
        /// The operator's stated reason, where the route carries one: the one place an IM Server,
        /// Core or plugin write records it. Older gateways send none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    #[serde(rename = "flare.audit.result.v1")]
    Result {
        request_id: String,
        at_ms: i64,
        scope: String,
        status: u16,
        duration_ms: u64,
        replayed: bool,
    },
    #[serde(rename = "flare.audit.effect.v1")]
    Effect {
        request_id: String,
        at_ms: i64,
        scope: String,
        source: String,
        actor_id: String,
        actor_type: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credential_id: Option<String>,
        permission: Option<String>,
        aggregate: String,
        aggregate_id: String,
        action: String,
        outcome: String,
        /// The operator's stated reason for the request (`x-audit-reason`, decoded), such as why
        /// a tenant was suspended or a role deleted. Absent when none was stated, so an
        /// effect without one keeps its earlier exact evidence.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// A change a context records with its reason and a digest of what changed
    /// (`record_change`). `action` is `<context>.<verb>`; `affected` counts what the change
    /// reached. Counts and state names only; never hosts, URLs or key material.
    #[serde(rename = "flare.audit.access_change.v1")]
    AccessChange {
        request_id: String,
        at_ms: i64,
        scope: String,
        source: String,
        actor_id: String,
        permission: Option<String>,
        aggregate: String,
        aggregate_id: String,
        action: String,
        reason: Option<String>,
        summary: String,
        affected: u32,
    },
}
impl Event {
    pub fn parse(payload: &[u8], subject: &str) -> Result<Self> {
        if payload.len() > 65536 {
            return Err(Error::bad("audit event exceeds limit"));
        }
        let event: Self =
            serde_json::from_slice(payload).map_err(|_| Error::bad("invalid audit event"))?;
        if !valid(event.request_id(), 128)
            || event.at_ms() < 0
            || !valid(event.scope(), 32)
            || !event
                .scope()
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            || subject != format!("flare.audit.v1.{}", event.scope())
        {
            return Err(Error::bad("invalid audit event identity"));
        }
        match &event {
            Self::BreakGlassLogin {
                scope,
                actor_id,
                session_id,
                severity,
                ..
            } => {
                if scope != "platform"
                    || !valid(actor_id, 128)
                    || uuid::Uuid::parse_str(session_id).is_err()
                    || severity != "critical"
                {
                    return Err(Error::bad("invalid emergency login evidence"));
                }
            }
            Self::StaffMailDelivery {
                request_id,
                scope,
                delivery_id,
                attempt_id,
                tenant_id,
                action,
                ..
            } => {
                if scope != "platform"
                    || uuid::Uuid::parse_str(delivery_id).is_err()
                    || uuid::Uuid::parse_str(attempt_id).is_err()
                    || request_id != &format!("mail:{delivery_id}:{attempt_id}")
                    || tenant_id.as_ref().is_some_and(|id| {
                        id.is_empty() || id.len() > 20 || !id.bytes().all(|b| b.is_ascii_digit())
                    })
                    || ![
                        "smtp_accepted",
                        "delivery_retry_recorded",
                        "delivery_failed",
                    ]
                    .contains(&action.as_str())
                {
                    return Err(Error::bad("invalid staff mail delivery evidence"));
                }
            }
            Self::JobStarted {
                job_id,
                run_id,
                handler,
                tenant_id,
                ..
            }
            | Self::JobFinished {
                job_id,
                run_id,
                handler,
                tenant_id,
                ..
            }
            | Self::JobEffect {
                job_id,
                run_id,
                handler,
                tenant_id,
                ..
            } => {
                if !valid(job_id, 128)
                    || !valid(run_id, 64)
                    || !valid(handler, 128)
                    || tenant_id.as_ref().is_some_and(|id| !valid(id, 20))
                    || event.request_id()
                        != match &event {
                            Self::JobEffect { tenant_id, .. } => format!(
                                "job:{run_id}:tenant:{}",
                                tenant_id.as_deref().unwrap_or("platform")
                            ),
                            _ => format!("job:{run_id}"),
                        }
                    || (!matches!(event, Self::JobEffect { .. }) && event.scope() != "platform")
                    || match &event {
                        Self::JobFinished { outcome, .. } => {
                            !["success", "failed", "timed_out"].contains(&outcome.as_str())
                        }
                        Self::JobEffect {
                            aggregate,
                            aggregate_id,
                            action,
                            outcome,
                            ..
                        } => {
                            !valid(aggregate, 64)
                                || !valid(aggregate_id, 128)
                                || !valid(action, 64)
                                || !valid(outcome, 32)
                        }
                        _ => false,
                    }
                {
                    return Err(Error::bad("invalid job evidence"));
                }
            }
            Self::Request {
                method,
                path,
                actor,
                client_ip,
                permission,
                idempotency_key,
                reason,
                ..
            } => {
                if !["POST", "PUT", "PATCH", "DELETE"].contains(&method.as_str())
                    || path.len() > 4096
                    || !path.starts_with('/')
                    || path.chars().any(char::is_control)
                    || client_ip.len() > 64
                    || permission.as_ref().is_some_and(|v| !valid(v, 128))
                    || idempotency_key.as_ref().is_some_and(|v| !valid(v, 128))
                    || reason.as_ref().is_some_and(|r| !stated(r, 512))
                    || actor.as_ref().is_some_and(|a| {
                        !valid(&a.id, 128)
                            || a.tenant_id.as_ref().is_some_and(|o| !valid(o, 20))
                            || !["session", "pat", "api_key"].contains(&a.credential.as_str())
                    })
                {
                    return Err(Error::bad("invalid audit request"));
                }
            }
            Self::Result {
                status,
                duration_ms,
                ..
            } if !(100..=599).contains(status) || *duration_ms > i64::MAX as u64 => {
                return Err(Error::bad("invalid audit result"));
            }
            Self::Effect {
                source,
                actor_id,
                actor_type,
                credential_id,
                permission,
                aggregate,
                aggregate_id,
                action,
                outcome,
                reason,
                ..
            } if !["staff", "service", "user"].contains(&actor_type.as_str())
                || (actor_type == "service"
                    && credential_id.as_deref().is_none_or(|id| !valid(id, 128)))
                || (actor_type != "service" && credential_id.is_some())
                || !valid(source, 64)
                || !valid(actor_id, 128)
                || !valid(aggregate, 64)
                || !valid(aggregate_id, 257)
                || !valid(action, 64)
                || !valid(outcome, 32)
                || permission.as_ref().is_some_and(|p| !valid(p, 128))
                || reason.as_ref().is_some_and(|r| !stated(r, 512)) =>
            {
                return Err(Error::bad("invalid audit effect"));
            }
            Self::AccessChange {
                source,
                actor_id,
                permission,
                aggregate,
                aggregate_id,
                action,
                reason,
                summary,
                ..
            } if !valid(source, 64)
                || !valid(actor_id, 128)
                || !valid(aggregate, 64)
                || !valid(aggregate_id, 257)
                || !change_action(action)
                || permission.as_ref().is_some_and(|p| !valid(p, 128))
                || reason.as_ref().is_some_and(|r| !stated(r, 2048))
                || !stated(summary, 512) =>
            {
                return Err(Error::bad("invalid access change evidence"));
            }
            _ => {}
        }
        Ok(event)
    }
    pub fn request_id(&self) -> &str {
        match self {
            Self::Request { request_id, .. }
            | Self::BreakGlassLogin { request_id, .. }
            | Self::StaffMailDelivery { request_id, .. }
            | Self::Result { request_id, .. }
            | Self::Effect { request_id, .. }
            | Self::AccessChange { request_id, .. }
            | Self::JobStarted { request_id, .. }
            | Self::JobFinished { request_id, .. }
            | Self::JobEffect { request_id, .. } => request_id,
        }
    }
    pub fn scope(&self) -> &str {
        match self {
            Self::Request { scope, .. }
            | Self::BreakGlassLogin { scope, .. }
            | Self::StaffMailDelivery { scope, .. }
            | Self::Result { scope, .. }
            | Self::Effect { scope, .. }
            | Self::AccessChange { scope, .. }
            | Self::JobStarted { scope, .. }
            | Self::JobFinished { scope, .. }
            | Self::JobEffect { scope, .. } => scope,
        }
    }
    pub fn at_ms(&self) -> i64 {
        match self {
            Self::Request { at_ms, .. }
            | Self::BreakGlassLogin { at_ms, .. }
            | Self::StaffMailDelivery { at_ms, .. }
            | Self::Result { at_ms, .. }
            | Self::Effect { at_ms, .. }
            | Self::AccessChange { at_ms, .. }
            | Self::JobStarted { at_ms, .. }
            | Self::JobFinished { at_ms, .. }
            | Self::JobEffect { at_ms, .. } => *at_ms,
        }
    }
    pub fn actor_id(&self) -> Option<&str> {
        match self {
            Self::Request { actor, .. } => actor.as_ref().map(|a| a.id.as_str()),
            Self::Effect { actor_id, .. } | Self::AccessChange { actor_id, .. } => Some(actor_id),
            Self::BreakGlassLogin { actor_id, .. } => Some(actor_id),
            Self::StaffMailDelivery { .. } => Some("system:staff-mail"),
            Self::JobStarted { .. } | Self::JobFinished { .. } | Self::JobEffect { .. } => {
                Some("system:scheduler")
            }
            _ => None,
        }
    }
    pub fn tenant_id(&self) -> Option<&str> {
        match self {
            Self::Request { actor, .. } => actor.as_ref().and_then(|a| a.tenant_id.as_deref()),
            Self::JobStarted { tenant_id, .. }
            | Self::StaffMailDelivery { tenant_id, .. }
            | Self::JobFinished { tenant_id, .. }
            | Self::JobEffect { tenant_id, .. } => tenant_id.as_deref(),
            _ => None,
        }
    }
    pub fn phase(&self) -> &str {
        match self {
            Self::Request { .. } | Self::JobStarted { .. } => "request",
            Self::Result { .. } | Self::JobFinished { .. } => "result",
            Self::Effect { .. }
            | Self::AccessChange { .. }
            | Self::JobEffect { .. }
            | Self::StaffMailDelivery { .. } => "effect",
            Self::BreakGlassLogin { .. } => "effect",
        }
    }
    pub fn source(&self) -> &str {
        match self {
            Self::Effect { source, .. } | Self::AccessChange { source, .. } => source,
            Self::BreakGlassLogin { .. } => "platform-iam",
            Self::StaffMailDelivery { .. } => "platform-worker",
            Self::JobStarted { .. } | Self::JobFinished { .. } | Self::JobEffect { .. } => {
                "platform-worker"
            }
            _ => "gateway",
        }
    }
    pub fn key(&self) -> String {
        match self {
            Self::BreakGlassLogin { session_id, .. } => format!("break_glass:{session_id}"),
            Self::StaffMailDelivery {
                delivery_id,
                attempt_id,
                ..
            } => format!("staff_mail:{delivery_id}:{attempt_id}"),
            Self::JobEffect {
                scope,
                aggregate,
                aggregate_id,
                action,
                ..
            } => format!(
                "job_effect:{}:{scope}:{}:{aggregate}:{}:{aggregate_id}:{}:{action}",
                scope.len(),
                aggregate.len(),
                aggregate_id.len(),
                action.len()
            ),
            Self::Effect {
                source,
                aggregate,
                aggregate_id,
                action,
                ..
            }
            | Self::AccessChange {
                source,
                aggregate,
                aggregate_id,
                action,
                ..
            } => format!(
                "effect:{}:{source}:{}:{aggregate}:{}:{aggregate_id}:{}:{action}",
                source.len(),
                aggregate.len(),
                aggregate_id.len(),
                action.len()
            ),
            _ => self.phase().into(),
        }
    }
}
/// Operator prose and digests: bounded, printable, not an identifier.
/// `<context>.<verb>[.<more>]`: lower-case segments of `[a-z][a-z0-9_]*`, at most 64 bytes.
pub(crate) fn change_action(v: &str) -> bool {
    let mut segments = 0;
    let shaped = v.len() <= 64
        && v.split('.').all(|segment| {
            segments += 1;
            segment.starts_with(|c: char| c.is_ascii_lowercase())
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        });
    shaped && segments >= 2
}
fn stated(v: &str, max: usize) -> bool {
    !v.trim().is_empty() && v.len() <= max && !v.chars().any(char::is_control)
}
fn valid(v: &str, max: usize) -> bool {
    !v.is_empty()
        && v.len() <= max
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'.' | b'*'))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn emergency_evidence_is_platform_only_typed_critical_and_secret_free() {
        let value = serde_json::json!({"event":"flare.audit.break_glass_login.v1","request_id":"request-1","at_ms":1,"scope":"platform","actor_id":"employee-1","session_id":uuid::Uuid::new_v4().to_string(),"severity":"critical"});
        let parse = |v: &serde_json::Value| {
            Event::parse(&serde_json::to_vec(v).unwrap(), "flare.audit.v1.platform")
        };
        let e = parse(&value).unwrap();
        assert_eq!(e.actor_id(), Some("employee-1"));
        assert_eq!(e.source(), "platform-iam");
        assert_eq!(e.phase(), "effect");
        for (key, bad) in [
            ("scope", "123"),
            ("actor_id", ""),
            ("session_id", "not-a-family"),
            ("severity", "info"),
            ("password", "forbidden"),
        ] {
            let mut changed = value.clone();
            changed[key] = serde_json::json!(bad);
            assert!(parse(&changed).is_err());
        }
    }
    #[test]
    fn access_change_evidence_is_typed_bounded_and_keeps_the_reason() {
        let value = serde_json::json!({"event":"flare.audit.access_change.v1","request_id":"r1","at_ms":1,"scope":"platform","source":"platform","actor_id":"staff-1","permission":"platform:access-publication:approve","aggregate":"access_change_set","aggregate_id":"cs-1","action":"access.publication.approved","reason":"摘除故障入口","summary":"apps=2 ap+0 ap-1","affected":2});
        let parse = |v: &serde_json::Value| {
            Event::parse(&serde_json::to_vec(v).unwrap(), "flare.audit.v1.platform")
        };
        let event = parse(&value).unwrap();
        assert_eq!(event.actor_id(), Some("staff-1"));
        assert_eq!(event.phase(), "effect");
        let mut release = value.clone();
        release["action"] = serde_json::json!("release.published");
        release["aggregate"] = serde_json::json!("release");
        assert!(
            parse(&release).is_ok(),
            "release changes share the evidence type"
        );
        let mut other = value.clone();
        other["action"] = serde_json::json!("iam.role_changed");
        assert!(parse(&other).is_ok(), "any context names its own changes");
        for (key, bad) in [
            ("action", serde_json::json!("changed")),
            ("action", serde_json::json!("Iam.changed")),
            ("action", serde_json::json!("iam..changed")),
            ("action", serde_json::json!("iam.changed-now")),
            (
                "action",
                serde_json::json!(format!("iam.{}", "x".repeat(61))),
            ),
            ("affected_apps", serde_json::json!(2)),
            ("reason", serde_json::json!("line\nbreak")),
            ("summary", serde_json::json!("")),
            ("summary", serde_json::json!("x".repeat(513))),
            ("private_key", serde_json::json!("forbidden")),
        ] {
            let mut changed = value.clone();
            changed[key] = bad;
            assert!(parse(&changed).is_err(), "{key}");
        }
    }
    #[test]
    fn request_evidence_keeps_a_bounded_reason() {
        let value = serde_json::json!({"event":"flare.audit.request.v1","request_id":"r1","at_ms":1,"scope":"acme","method":"POST","path":"/admin/v1/apps/acme/users/status/batch","permission":"im:users:freeze","actor":{"id":"staff-1","tenant_id":null,"credential":"session"},"client_ip":"10.0.0.9","idempotency_key":null,"reason":"批量清理"});
        let parse = |v: &serde_json::Value| {
            Event::parse(&serde_json::to_vec(v).unwrap(), "flare.audit.v1.acme")
        };
        let event = parse(&value).unwrap();
        assert_eq!(event.phase(), "request");
        let stored = serde_json::to_value(&event).unwrap();
        assert_eq!(stored["reason"], "批量清理");
        for bad in ["line\nbreak".to_owned(), "字".repeat(171)] {
            let mut changed = value.clone();
            changed["reason"] = serde_json::json!(bad);
            assert!(parse(&changed).is_err(), "{bad:?}");
        }
        assert_eq!("字".repeat(171).len(), 513);
        let mut unstated = value;
        unstated.as_object_mut().unwrap().remove("reason");
        let event = parse(&unstated).unwrap();
        let stored = serde_json::to_value(&event).unwrap();
        assert!(stored.get("reason").is_none(), "{stored}");
        assert_eq!(stored["path"], "/admin/v1/apps/acme/users/status/batch");
    }
    #[test]
    fn mail_worker_evidence_has_real_bounded_identity_not_staff_or_api_key() {
        let delivery = uuid::Uuid::new_v4().to_string();
        let attempt = uuid::Uuid::new_v4().to_string();
        let value = serde_json::json!({"event":"flare.audit.staff_mail_delivery.v1","request_id":format!("mail:{delivery}:{attempt}"),"at_ms":1,"scope":"platform","delivery_id":delivery,"attempt_id":attempt,"tenant_id":null,"action":"smtp_accepted"});
        let parse = |v: &serde_json::Value| {
            Event::parse(&serde_json::to_vec(v).unwrap(), "flare.audit.v1.platform")
        };
        let event = parse(&value).unwrap();
        assert_eq!(event.actor_id(), Some("system:staff-mail"));
        assert_eq!(event.source(), "platform-worker");
        assert_eq!(event.phase(), "effect");
        for (field, replacement) in [
            ("scope", serde_json::json!("another")),
            ("attempt_id", serde_json::json!("fake")),
            ("action", serde_json::json!("password_replaced")),
            ("tenant_id", serde_json::json!("not-a-tenant")),
            ("request_id", serde_json::json!("other")),
        ] {
            let mut bad = value.clone();
            bad[field] = replacement;
            assert!(parse(&bad).is_err());
        }
        let mut bad = value;
        bad["token"] = serde_json::json!("never accepted");
        assert!(parse(&bad).is_err());
    }
    #[test]
    fn typed_events_reject_secrets_and_subject_scope_mismatch() {
        let bytes=br#"{"event":"flare.audit.result.v1","request_id":"r1","at_ms":1,"scope":"123","status":200,"duration_ms":5,"replayed":false}"#;
        assert!(Event::parse(bytes, "flare.audit.v1.123").is_ok());
        assert!(Event::parse(bytes, "flare.audit.v1.456").is_err());
        let mut raw: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        raw["access_token"] = "secret".into();
        assert!(Event::parse(&serde_json::to_vec(&raw).unwrap(), "flare.audit.v1.123").is_err());
    }
    #[test]
    fn machine_effect_has_explicit_credential_and_never_impersonates_staff() {
        let mut value = serde_json::json!({"event":"flare.audit.effect.v1","request_id":"r1","at_ms":1,"scope":"app-a","source":"flare-group","actor_id":"sa-a","actor_type":"service","credential_id":"key-a","permission":"platform.groups.write","aggregate":"group","aggregate_id":"g1","action":"put","outcome":"committed"});
        let parse = |v: &serde_json::Value| {
            Event::parse(&serde_json::to_vec(v).unwrap(), "flare.audit.v1.app-a")
        };
        assert!(parse(&value).is_ok());
        value.as_object_mut().unwrap().remove("credential_id");
        assert!(parse(&value).is_err());
        value["actor_type"] = "user".into();
        assert!(parse(&value).is_ok());
        value["credential_id"] = "key-a".into();
        assert!(parse(&value).is_err());
    }
    #[test]
    fn effect_carries_an_optional_stated_reason() {
        let value = serde_json::json!({"event":"flare.audit.effect.v1","request_id":"r1","at_ms":1,"scope":"platform","source":"platform","actor_id":"staff-1","actor_type":"staff","permission":"catalog:applications:update","aggregate":"application","aggregate_id":"201","action":"suspended","outcome":"committed","reason":"违规内容"});
        let parse = |v: &serde_json::Value| {
            Event::parse(&serde_json::to_vec(v).unwrap(), "flare.audit.v1.platform")
        };
        let event = parse(&value).unwrap();
        assert_eq!(serde_json::to_value(&event).unwrap()["reason"], "违规内容");
        for bad in ["a\nb".to_owned(), "a".repeat(513)] {
            let mut changed = value.clone();
            changed["reason"] = serde_json::json!(bad);
            assert!(parse(&changed).is_err(), "{bad:?}");
        }
        let mut unstated = value;
        unstated.as_object_mut().unwrap().remove("reason");
        let event = parse(&unstated).unwrap();
        assert_eq!(
            String::from_utf8(serde_json::to_vec(&event).unwrap()).unwrap(),
            r#"{"event":"flare.audit.effect.v1","request_id":"r1","at_ms":1,"scope":"platform","source":"platform","actor_id":"staff-1","actor_type":"staff","permission":"catalog:applications:update","aggregate":"application","aggregate_id":"201","action":"suspended","outcome":"committed"}"#,
            "an effect without a reason keeps its earlier exact evidence"
        );
    }
    #[test]
    fn worker_evidence_has_exact_run_identity_and_never_accepts_params() {
        let mut raw = serde_json::json!({"event":"flare.audit.job_started.v1","request_id":"job:run-1","at_ms":1,"scope":"platform","job_id":"1","run_id":"run-1","handler":"system.heartbeat","tenant_id":null});
        assert!(
            Event::parse(
                &serde_json::to_vec(&raw).unwrap(),
                "flare.audit.v1.platform"
            )
            .is_ok()
        );
        raw["params"] = serde_json::json!({"secret":"not-allowed"});
        assert!(
            Event::parse(
                &serde_json::to_vec(&raw).unwrap(),
                "flare.audit.v1.platform"
            )
            .is_err()
        );
        raw.as_object_mut().unwrap().remove("params");
        raw["request_id"] = "job:run-1-other".into();
        assert!(
            Event::parse(
                &serde_json::to_vec(&raw).unwrap(),
                "flare.audit.v1.platform"
            )
            .is_err()
        );
    }
}
