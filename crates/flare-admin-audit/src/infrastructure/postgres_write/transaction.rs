//! Request correlation is scoped by the authenticated composition root. Effects
//! borrow the business transaction; no detached publication or second commit.
use super::events::{ResourceScope, Store, resource_owner};
use crate::domain::events::Event;
use flare_admin_kernel::{Error, Result};
use sqlx::{Postgres, Transaction};
use std::future::Future;

#[derive(Clone)]
pub struct WriteContext {
    pub request_id: String,
    pub actor_id: String,
    pub actor_tenant: Option<String>,
    pub permission: Option<String>,
    /// The operator's stated reason (`x-audit-reason`, decoded), copied into each effect the
    /// request records.
    pub reason: Option<String>,
}
tokio::task_local! { static CONTEXT: WriteContext; }
tokio::task_local! { static REQUEST: String; }
/// Trusted composition-root correlation, including public login/refresh (no actor yet).
pub async fn request_scope<F: Future>(id: String, work: F) -> F::Output {
    REQUEST.scope(id, work).await
}
pub async fn identity_effect(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    session: &str,
    action: &str,
) -> Result<()> {
    identity_aggregate_effect(tx, subject, tenant, session, "staff_session", action).await
}
/// Critical login evidence is also the durable operations notification. It is
/// committed with the family, never detached, logged with credentials, or sent
/// before COMMIT. The existing platform-only audit health feed exposes it.
pub async fn break_glass_login(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    session: &str,
) -> Result<()> {
    let event = Event::BreakGlassLogin {
        request_id: REQUEST
            .try_with(Clone::clone)
            .unwrap_or_else(|_| format!("identity:{}", uuid::Uuid::new_v4())),
        at_ms: sqlx::query_scalar("SELECT public.ms_now()")
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| Error::Unavailable)?,
        scope: "platform".into(),
        actor_id: subject.into(),
        session_id: session.into(),
        severity: "critical".into(),
    };
    let bytes = serde_json::to_vec(&event).map_err(|_| Error::Unavailable)?;
    Event::parse(&bytes, "flare.audit.v1.platform")?;
    Store::ingest_in(tx, &event, None, false, None).await?;
    Ok(())
}
/// Password/MFA challenges have no authenticated HTTP actor yet. Correlate the
/// trusted, locked IAM subject rather than silently dropping their audit.
pub async fn staff_mfa_effect(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    credential: &str,
    action: &str,
) -> Result<()> {
    if WriteContext::capture().is_some() {
        return record_resolved(
            tx,
            subject,
            tenant,
            None,
            None,
            "staff_mfa",
            credential,
            action,
        )
        .await;
    }
    identity_aggregate_effect(tx, subject, tenant, credential, "staff_mfa", action).await
}
/// IAM has admitted a command assurance request. Always records evidence, even outside HTTP
/// correlation; the bearer proof and the command body are never fields.
pub async fn staff_command_assurance_effect(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    command_id: &str,
    action: &str,
) -> Result<()> {
    const AGGREGATE: &str = "staff_command_assurance";
    if WriteContext::capture().is_some() {
        return record_resolved(
            tx, subject, tenant, None, None, AGGREGATE, command_id, action,
        )
        .await;
    }
    identity_aggregate_effect(tx, subject, tenant, command_id, AGGREGATE, action).await
}
/// IAM has already locked and validated this subject. No token/mail body is recorded.
pub async fn staff_mail_effect(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    id: &str,
    action: &str,
) -> Result<()> {
    if let Some(context) = WriteContext::capture() {
        return record_resolved(
            tx,
            &context.actor_id,
            tenant,
            None,
            None,
            "staff_mail",
            id,
            action,
        )
        .await;
    }
    identity_aggregate_effect(tx, subject, tenant, id, "staff_mail", action).await
}
async fn identity_aggregate_effect(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    id: &str,
    aggregate: &str,
    action: &str,
) -> Result<()> {
    let event = Event::Effect {
        request_id: REQUEST
            .try_with(Clone::clone)
            .unwrap_or_else(|_| format!("identity:{}", uuid::Uuid::new_v4())),
        at_ms: sqlx::query_scalar("SELECT public.ms_now()")
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| Error::Unavailable)?,
        scope: "platform".into(),
        source: "platform-iam".into(),
        actor_id: subject.into(),
        actor_type: "staff".into(),
        credential_id: None,
        permission: None,
        aggregate: aggregate.into(),
        aggregate_id: id.into(),
        action: action.into(),
        outcome: "committed".into(),
        reason: None,
    };
    let bytes = serde_json::to_vec(&event).map_err(|_| Error::Unavailable)?;
    Event::parse(&bytes, "flare.audit.v1.platform")?;
    Store::ingest_in(tx, &event, tenant, false, None).await?;
    Ok(())
}
/// Actual worker lease identity, not the recipient, an invented API Key or a
/// fabricated scheduler run. Queue and delivery share the real delivery ID.
pub async fn staff_mail_delivery(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Option<&str>,
    id: &str,
    attempt: &str,
    status: &str,
) -> Result<()> {
    let event = Event::StaffMailDelivery {
        request_id: format!("mail:{id}:{attempt}"),
        at_ms: sqlx::query_scalar("SELECT public.ms_now()")
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| Error::Unavailable)?,
        scope: "platform".into(),
        delivery_id: id.into(),
        attempt_id: attempt.into(),
        tenant_id: tenant.map(str::to_owned),
        action: match status {
            "sent" => "smtp_accepted",
            "pending" => "delivery_retry_recorded",
            "failed" => "delivery_failed",
            _ => return Err(Error::Unavailable),
        }
        .into(),
    };
    let bytes = serde_json::to_vec(&event).map_err(|_| Error::Unavailable)?;
    Event::parse(&bytes, "flare.audit.v1.platform")?;
    Store::ingest_in(tx, &event, tenant, false, None).await?;
    Ok(())
}
impl WriteContext {
    pub fn capture() -> Option<Self> {
        CONTEXT.try_with(Clone::clone).ok()
    }
    pub async fn run<F: Future>(self, work: F) -> F::Output {
        CONTEXT.scope(self, work).await
    }
}

/// Only mutation paths call this, after their actual change and before COMMIT.
/// Replay/no-op branches deliberately do not create another committed effect.
pub async fn record_current(
    tx: &mut Transaction<'static, Postgres>,
    tenant: Option<&str>,
    resource: Option<ResourceScope<'_>>,
    aggregate: &str,
    id: &str,
    action: &str,
) -> Result<()> {
    let actor = WriteContext::capture()
        .map(|c| c.actor_id)
        .unwrap_or_default();
    record(tx, &actor, tenant, resource, aggregate, id, action).await
}

/// A staff request's effect (or, outside one, the running job's). A resource-scoped effect
/// is recorded only when the host port names `tenant` as the resource's owner.
pub async fn record(
    tx: &mut Transaction<'static, Postgres>,
    actor: &str,
    tenant: Option<&str>,
    resource: Option<ResourceScope<'_>>,
    aggregate: &str,
    id: &str,
    action: &str,
) -> Result<()> {
    let owner = owned_by(tx, resource.as_ref(), tenant).await?;
    let resource = resource.as_ref().map(|r| r.id);
    record_resolved(
        tx,
        actor,
        tenant,
        resource,
        owner.as_deref(),
        aggregate,
        id,
        action,
    )
    .await
}

/// [`record`] once a resource's owner was read through the port (`None` when platform-scoped).
#[allow(clippy::too_many_arguments)]
async fn record_resolved(
    tx: &mut Transaction<'_, Postgres>,
    actor: &str,
    tenant: Option<&str>,
    resource: Option<&str>,
    owner: Option<&str>,
    aggregate: &str,
    id: &str,
    action: &str,
) -> Result<()> {
    let Ok(context) = CONTEXT.try_with(Clone::clone) else {
        return super::super::postgres_read::jobs::effect_resolved(
            tx,
            tenant,
            resource,
            owner,
            aggregate,
            id,
            action,
            "committed",
        )
        .await;
    };
    if context.actor_id != actor
        || context
            .actor_tenant
            .as_deref()
            .is_some_and(|own| Some(own) != tenant)
    {
        return Err(Error::Forbidden);
    }
    let at_ms = sqlx::query_scalar("SELECT public.ms_now()")
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| Error::Unavailable)?;
    let event = staff_effect(&context, at_ms, resource, aggregate, id, action);
    // Same strict payload boundary as consumed events; never serialize a body,
    // password, token, role bundle or arbitrary domain object into audit JSON.
    let payload = serde_json::to_vec(&event).map_err(|_| Error::Unavailable)?;
    Event::parse(&payload, &format!("flare.audit.v1.{}", event.scope()))?;
    Store::ingest_in(tx, &event, tenant, false, owner).await?;
    Ok(())
}

/// The port's owner of a resource-scoped write, which must be the tenant the writer acts in.
pub(crate) async fn owned_by(
    tx: &mut Transaction<'static, Postgres>,
    resource: Option<&ResourceScope<'_>>,
    tenant: Option<&str>,
) -> Result<Option<String>> {
    let owner = resource_owner(tx, resource).await?;
    if owner.is_some() && owner.as_deref() != tenant {
        return Err(Error::bad("audit effect resource ownership mismatch"));
    }
    Ok(owner)
}

/// The effect [`record`] commits for a staff request: its correlation, actor, permission and
/// stated reason, never the request body.
fn staff_effect(
    context: &WriteContext,
    at_ms: i64,
    resource: Option<&str>,
    aggregate: &str,
    id: &str,
    action: &str,
) -> Event {
    Event::Effect {
        request_id: context.request_id.clone(),
        at_ms,
        scope: resource.unwrap_or("platform").into(),
        source: "platform".into(),
        actor_id: context.actor_id.clone(),
        actor_type: "staff".into(),
        credential_id: None,
        permission: context.permission.clone(),
        aggregate: aggregate.into(),
        aggregate_id: id.into(),
        action: action.into(),
        outcome: "committed".into(),
        reason: context.reason.clone(),
    }
}

/// A change a context made, recorded with its reason and a digest. No body, host, URL or key
/// material: counts and state names only.
pub struct Change<'a> {
    /// `<context>.<verb>`, starting with the recording context's name.
    pub action: &'a str,
    pub aggregate: &'a str,
    pub aggregate_id: &'a str,
    pub reason: Option<&'a str>,
    pub summary: &'a str,
    /// How many items the change reached.
    pub affected: u32,
    /// The resource the change is scoped to; its owning tenant comes from the host port.
    /// `None` records a platform-scoped change.
    pub resource: Option<ResourceScope<'a>>,
}

/// Records `change` inside the caller's transaction. A staff request is attributed to its
/// actor; outside one (a worker) each record stands alone, because a retried change set repeats
/// the same action on the same aggregate.
pub async fn record_change(
    tx: &mut Transaction<'static, Postgres>,
    change: Change<'_>,
    context: &str,
) -> Result<()> {
    if !change
        .action
        .strip_prefix(context)
        .is_some_and(|verb| verb.starts_with('.'))
    {
        return Err(Error::bad("change action must belong to its context"));
    }
    let owner = resource_owner(tx, change.resource.as_ref()).await?;
    let at_ms: i64 = sqlx::query_scalar("SELECT public.ms_now()")
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| Error::Unavailable)?;
    let (request_id, source, actor_id, permission) = match WriteContext::capture() {
        Some(context) => (
            context.request_id,
            "platform",
            context.actor_id,
            context.permission,
        ),
        None => (
            format!(
                "{context}:{}:{}:{at_ms}",
                change.aggregate_id, change.action
            ),
            "platform-worker",
            format!("system:{context}-worker"),
            None,
        ),
    };
    let event = Event::AccessChange {
        request_id,
        at_ms,
        scope: change.resource.as_ref().map_or("platform", |r| r.id).into(),
        source: source.into(),
        actor_id,
        permission,
        aggregate: change.aggregate.into(),
        aggregate_id: change.aggregate_id.into(),
        action: change.action.into(),
        reason: change.reason.map(str::to_owned),
        summary: change.summary.into(),
        affected: change.affected,
    };
    let payload = serde_json::to_vec(&event).map_err(|_| Error::Unavailable)?;
    Event::parse(&payload, &format!("flare.audit.v1.{}", event.scope()))?;
    Store::ingest_in(tx, &event, owner.as_deref(), false, owner.as_deref()).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn context(id: &str) -> WriteContext {
        WriteContext {
            request_id: id.into(),
            actor_id: "11".into(),
            actor_tenant: Some("101".into()),
            permission: Some("catalog:resources:create".into()),
            reason: None,
        }
    }
    #[test]
    fn record_copies_the_stated_reason_into_the_effect() {
        let stated = WriteContext {
            reason: Some("停用测试".into()),
            ..context("stated")
        };
        let effect = staff_effect(&stated, 7, Some("201"), "resource", "201", "suspended");
        let payload = serde_json::to_vec(&effect).unwrap();
        Event::parse(&payload, "flare.audit.v1.201").unwrap();
        let payload: serde_json::Value = serde_json::from_slice(&payload).unwrap();
        assert_eq!(payload["reason"], "停用测试");
        assert_eq!(payload["request_id"], "stated");
        assert_eq!(payload["action"], "suspended");
        let effect = staff_effect(&context("unstated"), 7, None, "tenant", "101", "resumed");
        let payload = serde_json::to_value(&effect).unwrap();
        assert!(payload.get("reason").is_none(), "{payload}");
    }
    #[tokio::test]
    async fn scoped_context_is_restored_and_never_inherited_by_spawn() {
        assert!(CONTEXT.try_with(|_| ()).is_err());
        context("outer")
            .run(async {
                assert_eq!(CONTEXT.with(|c| c.request_id.clone()), "outer");
                context("inner")
                    .run(async {
                        assert_eq!(CONTEXT.with(|c| c.request_id.clone()), "inner");
                    })
                    .await;
                assert_eq!(CONTEXT.with(|c| c.request_id.clone()), "outer");
                assert!(
                    tokio::spawn(async { CONTEXT.try_with(|_| ()).is_err() })
                        .await
                        .unwrap()
                );
            })
            .await;
        assert!(CONTEXT.try_with(|_| ()).is_err());
    }
}
