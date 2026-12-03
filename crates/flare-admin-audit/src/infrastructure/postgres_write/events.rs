//! Durable event merge and bounded read model. Payloads have already crossed
//! the strict typed boundary; no secret/body JSON or data-plane SQL is accepted.
use crate::domain::events::Event;
use flare_admin_kernel::{Error, Result};
use flare_admin_kernel::{InTx, resources::TenantResources};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction};
use std::sync::Arc;

/// This consumer's row in the kernel consumer health table.
const CONSUMER: &str = "platform-audit";
/// Durable audit events. An event scoped to a resource (rather than `platform`) is recorded
/// under the tenant that owns it, resolved through the host's [`TenantResources`].
#[derive(Clone)]
pub struct Store {
    pool: PgPool,
    resources: Arc<dyn TenantResources>,
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    pub tenant_id: Option<String>,
    pub resource_id: Option<String>,
    pub actor_id: Option<String>,
    pub request_id: Option<String>,
    /// Requests last seen at or after this time (Unix milliseconds).
    pub from_ms: Option<i64>,
    /// Requests last seen at or before this time (Unix milliseconds).
    pub to_ms: Option<i64>,
    /// `create` (POST), `update` (PUT or PATCH) or `delete` (DELETE). Worker runs have no method
    /// and match none.
    pub action: Option<String>,
    /// `succeeded`, `failed` or `unconfirmed`, over the correlated state.
    pub outcome: Option<String>,
    /// Text found, ignoring case and taken literally, in the request ID, path, actor name or
    /// stated reason, or in any effect's aggregate ID or reason.
    pub keyword: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}
/// One correlated row per request: platform evidence merged with the operation log, and the
/// state the list shows. The count and the page read these rows under the same condition.
const REQUESTS: &str = "WITH j AS (SELECT COALESCE(m.request_id,l.request_id) request_id,COALESCE(m.tenant_id,l.tenant_id) tenant_id,m.resource_id,COALESCE(m.actor_id,l.actor_id) actor_id,COALESCE(m.first_at,l.created_at) first_at,COALESCE(m.last_at,l.created_at) last_at,COALESCE(m.request,CASE WHEN l.request_id IS NOT NULL THEN jsonb_build_object('source','platform','request_id',l.request_id,'method',l.method,'path',l.path,'actor_id',l.actor_id,'actor_name',l.actor_name,'client_ip',l.ip) END) request,COALESCE(m.result,CASE WHEN l.status>0 THEN jsonb_build_object('source','platform','request_id',l.request_id,'status',l.status,'duration_ms',l.duration_ms) END) result FROM platform_audit.management_request_summaries m FULL JOIN platform_audit.operation_log_entries l USING(request_id)), r AS (SELECT j.*,CASE WHEN j.result->>'event'='flare.audit.job_finished.v1' THEN CASE j.result->>'outcome' WHEN 'success' THEN 'worker_completed' WHEN 'timed_out' THEN 'worker_timed_out' ELSE 'worker_failed' END WHEN j.result IS NULL AND EXISTS(SELECT 1 FROM platform_audit.management_events WHERE request_id=j.request_id AND phase='effect' AND source='platform-worker') THEN 'worker_effect_recorded' WHEN j.result IS NULL AND j.request->>'event'='flare.audit.job_started.v1' THEN 'worker_running' WHEN j.result IS NULL THEN 'pending_result' WHEN (j.result->>'status')::int>=400 AND EXISTS(SELECT 1 FROM platform_audit.management_events WHERE request_id=j.request_id AND phase='effect') THEN 'effect_recorded_response_failed' WHEN (j.result->>'status')::int>=400 THEN 'request_failed' WHEN EXISTS(SELECT 1 FROM platform_audit.management_events WHERE request_id=j.request_id AND phase='effect') THEN 'effect_recorded' ELSE 'effect_unconfirmed' END state FROM j)";
/// `$1` tenant, `$2` resource, `$3` actor, `$4` request ID, `$5`/`$6` time range, `$7`
/// methods, `$8` states, `$9` keyword. `position` keeps `%` and `_` literal, unlike `ILIKE`.
const CONDITION: &str = "($1::text IS NULL OR r.tenant_id=$1) AND ($2::text IS NULL OR EXISTS(SELECT 1 FROM platform_audit.management_events e WHERE e.request_id=r.request_id AND e.resource_id=$2)) AND ($3::text IS NULL OR r.actor_id=$3) AND ($4::text IS NULL OR r.request_id=$4) AND ($5::bigint IS NULL OR r.last_at>=$5) AND ($6::bigint IS NULL OR r.last_at<=$6) AND ($7::text[] IS NULL OR r.request->>'method'=ANY($7)) AND ($8::text[] IS NULL OR r.state=ANY($8)) AND ($9::text IS NULL OR position(lower($9) in lower(r.request_id))>0 OR position(lower($9) in lower(r.request->>'path'))>0 OR position(lower($9) in lower(r.request->>'actor_name'))>0 OR position(lower($9) in lower(r.request->>'reason'))>0 OR EXISTS(SELECT 1 FROM platform_audit.management_events e WHERE e.request_id=r.request_id AND e.phase='effect' AND (position(lower($9) in lower(e.payload->>'aggregate_id'))>0 OR position(lower($9) in lower(e.payload->>'reason'))>0)))";
/// A resource an audit effect is scoped to, with the host port that says which tenant owns
/// it. Writers never state the owner of a resource themselves.
pub struct ResourceScope<'a> {
    pub id: &'a str,
    pub owners: &'a dyn TenantResources,
}

/// The tenant that owns `scope`'s resource, read through the host port in `tx`; `None` for a
/// platform-scoped write. An unknown resource is refused.
pub(crate) async fn resource_owner(
    tx: &mut Transaction<'static, Postgres>,
    scope: Option<&ResourceScope<'_>>,
) -> Result<Option<String>> {
    let Some(scope) = scope else {
        return Ok(None);
    };
    let id = flare_admin_kernel::resources::resource_id(scope.id)?;
    let owner = scope.owners.owner(&mut InTx::new(tx), id).await?;
    owner
        .map(Some)
        .ok_or_else(|| Error::bad("audit resource is unknown"))
}

/// The resource an event is scoped to; `None` for the platform scope.
fn resource(event: &Event) -> Option<&str> {
    (event.scope() != "platform").then_some(event.scope())
}
/// The HTTP methods an `action` filter selects.
fn action_methods(action: &str) -> Option<&'static [&'static str]> {
    match action {
        "create" => Some(&["POST"]),
        "update" => Some(&["PUT", "PATCH"]),
        "delete" => Some(&["DELETE"]),
        _ => None,
    }
}
/// The correlated states an `outcome` filter selects.
fn outcome_states(outcome: &str) -> Option<&'static [&'static str]> {
    match outcome {
        "succeeded" => Some(&[
            "effect_recorded",
            "effect_recorded_response_failed",
            "worker_completed",
            "worker_effect_recorded",
        ]),
        "failed" => Some(&["request_failed", "worker_failed", "worker_timed_out"]),
        "unconfirmed" => Some(&["effect_unconfirmed", "pending_result", "worker_running"]),
        _ => None,
    }
}
impl Store {
    pub fn new(pool: PgPool, resources: Arc<dyn TenantResources>) -> Self {
        Self { pool, resources }
    }
    pub async fn ingest(&self, event: &Event) -> Result<bool> {
        // Local IAM evidence is written ONLY through its owning transaction.
        // A data-plane broker publisher must not fabricate emergency logins.
        if matches!(event, Event::BreakGlassLogin { .. }) {
            return Err(Error::bad("local IAM evidence is not a data-plane event"));
        }
        let mut tx = self.pool.begin().await.map_err(storage)?;
        let owner = match resource(event) {
            Some(resource) => {
                self.resources
                    .owner(&mut InTx::new(&mut tx), resource)
                    .await?
            }
            None => None,
        };
        let inserted = Self::ingest_in(&mut tx, event, None, true, owner.as_deref()).await?;
        tx.commit().await.map_err(storage)?;
        Ok(inserted)
    }
    pub(crate) async fn ingest_in(
        tx: &mut Transaction<'_, Postgres>,
        event: &Event,
        target_tenant: Option<&str>,
        consumer: bool,
        resource_owner: Option<&str>,
    ) -> Result<bool> {
        let resource = resource(event);
        let tenant = match resource {
            Some(_) => Some(
                resource_owner
                    .ok_or_else(|| Error::bad("audit resource is unknown"))?
                    .to_owned(),
            ),
            None => target_tenant.or(event.tenant_id()).map(str::to_owned),
        };
        if event
            .tenant_id()
            .is_some_and(|claimed| tenant.as_deref() != Some(claimed))
        {
            return Err(Error::bad("audit tenant does not own resource"));
        }
        if target_tenant
            .zip(tenant.as_deref())
            .is_some_and(|(expected, actual)| expected != actual)
        {
            return Err(Error::bad("audit effect resource ownership mismatch"));
        }
        let actor = event.actor_id();
        let payload = serde_json::to_value(event).map_err(|_| Error::Unavailable)?;
        sqlx::query("INSERT INTO platform_audit.management_requests(request_id,tenant_id,resource_id,actor_id,first_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING")
            .bind(event.request_id()).bind(&tenant).bind(resource).bind(actor).bind(event.at_ms()).execute(&mut **tx).await.map_err(storage)?;
        let row = sqlx::query(
            "SELECT tenant_id,actor_id FROM platform_audit.management_requests WHERE request_id=$1",
        )
        .bind(event.request_id())
        .fetch_one(&mut **tx)
        .await
        .map_err(storage)?;
        if row
            .get::<Option<String>, _>("tenant_id")
            .as_deref()
            .zip(tenant.as_deref())
            .is_some_and(|(a, b)| a != b)
            || row
                .get::<Option<String>, _>("actor_id")
                .as_deref()
                .zip(actor)
                .is_some_and(|(a, b)| a != b)
        {
            return Err(Error::bad("audit correlation identity mismatch"));
        }
        let inserted=sqlx::query("INSERT INTO platform_audit.management_events(request_id,event_key,phase,source,payload,resource_id,tenant_id,actor_id,at_ms) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT DO NOTHING")
            .bind(event.request_id()).bind(event.key()).bind(event.phase()).bind(event.source()).bind(&payload).bind(resource).bind(&tenant).bind(actor).bind(event.at_ms()).execute(&mut **tx).await.map_err(storage)?.rows_affected()>0;
        if !inserted {
            let previous:Value=sqlx::query_scalar("SELECT payload FROM platform_audit.management_events WHERE request_id=$1 AND event_key=$2").bind(event.request_id()).bind(event.key()).fetch_one(&mut **tx).await.map_err(storage)?;
            if previous != payload {
                return Err(Error::bad("audit event key reused with altered evidence"));
            }
        }
        // Audit rows are append-only: the request summary is read from its events.
        if inserted && consumer {
            flare_admin_kernel::persistence::consumer_health::recorded(tx, CONSUMER).await?;
        }
        Ok(inserted)
    }
    pub async fn rejected(&self) -> Result<()> {
        flare_admin_kernel::persistence::consumer_health::rejected(&self.pool, CONSUMER).await
    }
    pub async fn requests(&self, actor_tenant: Option<&str>, filter: Filter) -> Result<Value> {
        for value in [
            &filter.tenant_id,
            &filter.resource_id,
            &filter.actor_id,
            &filter.request_id,
        ]
        .into_iter()
        .flatten()
        {
            if value.is_empty() || value.len() > 128 || value.chars().any(char::is_control) {
                return Err(Error::bad("invalid audit filter"));
            }
        }
        let invalid = || Error::bad("invalid audit filter");
        if filter.from_ms.is_some_and(|at| at < 0)
            || filter.to_ms.is_some_and(|at| at < 0)
            || filter
                .from_ms
                .zip(filter.to_ms)
                .is_some_and(|(from, to)| from > to)
            || filter.keyword.as_ref().is_some_and(|k| {
                k.is_empty() || k.chars().count() > 128 || k.chars().any(char::is_control)
            })
        {
            return Err(invalid());
        }
        let texts = |values: &[&str]| values.iter().map(|v| v.to_string()).collect::<Vec<_>>();
        let methods = match filter.action.as_deref() {
            Some(action) => Some(texts(action_methods(action).ok_or_else(invalid)?)),
            None => None,
        };
        let states = match filter.outcome.as_deref() {
            Some(outcome) => Some(texts(outcome_states(outcome).ok_or_else(invalid)?)),
            None => None,
        };
        if actor_tenant
            .zip(filter.tenant_id.as_deref())
            .is_some_and(|(a, b)| a != b)
        {
            return Err(Error::Forbidden);
        }
        let tenant = actor_tenant.or(filter.tenant_id.as_deref());
        let mut tx = self.pool.begin().await.map_err(storage)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        sqlx::query("SELECT set_config('statement_timeout','5000ms',true)")
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        let page = filter.page.unwrap_or(1).clamp(1, 1000000);
        let size = filter.page_size.unwrap_or(20).clamp(1, 100);
        let total: i64 = sqlx::query_scalar(&format!(
            "{REQUESTS} SELECT count(*) FROM r WHERE {CONDITION}"
        ))
        .bind(tenant)
        .bind(&filter.resource_id)
        .bind(&filter.actor_id)
        .bind(&filter.request_id)
        .bind(filter.from_ms)
        .bind(filter.to_ms)
        .bind(&methods)
        .bind(&states)
        .bind(&filter.keyword)
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?;
        let items:Vec<Value>=sqlx::query_scalar(&format!("{REQUESTS} SELECT to_jsonb(r)||jsonb_build_object('effects',COALESCE((SELECT jsonb_agg(payload ORDER BY received_at,event_key) FROM (SELECT payload,received_at,event_key FROM platform_audit.management_events WHERE request_id=r.request_id AND phase='effect' ORDER BY received_at,event_key LIMIT 100) e),'[]'::jsonb),'effect_count',(SELECT count(*) FROM platform_audit.management_events WHERE request_id=r.request_id AND phase='effect')) FROM r WHERE {CONDITION} ORDER BY r.last_at DESC,r.request_id DESC LIMIT $10 OFFSET $11"))
            .bind(tenant).bind(&filter.resource_id).bind(&filter.actor_id).bind(&filter.request_id)
            .bind(filter.from_ms).bind(filter.to_ms).bind(&methods).bind(&states).bind(&filter.keyword)
            .bind(size).bind((page-1)*size).fetch_all(&mut *tx).await.map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
    }
    pub async fn health(&self) -> Result<Value> {
        let row =
            flare_admin_kernel::persistence::consumer_health::read(&self.pool, CONSUMER).await?;
        let mut health =
            row.unwrap_or_else(|| json!({"state":"not_observed","last_received_at":null}));
        // Fixed fields only: no cookie, JWT, credential, password or request body.
        // A bounded notification feed, NOT a claim that an external pager received it.
        let alerts:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('severity','critical','kind','break_glass_login','request_id',request_id,'employee_id',payload->>'actor_id','session_id',payload->>'session_id','at_ms',payload->'at_ms') FROM platform_audit.management_events WHERE tenant_id IS NULL AND resource_id IS NULL AND phase='effect' AND source='platform-iam' AND payload->>'event'='flare.audit.break_glass_login.v1' ORDER BY received_at DESC,request_id DESC LIMIT 20")
            .fetch_all(&self.pool).await.map_err(storage)?;
        health["critical_alerts"] = json!(alerts);
        health["critical_alerts_limit"] = json!(20);
        Ok(health)
    }
}
fn storage(_: sqlx::Error) -> Error {
    Error::Unavailable
}
