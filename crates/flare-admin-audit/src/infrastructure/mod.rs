use crate::domain::read_repo::{AuditFilter, AuditReadModel, Scope};
use crate::domain::write_repo::AuditRepository;
use crate::domain::{Completion, Operation};
use async_trait::async_trait;
use flare_admin_kernel::Result;
use serde_json::Value;
use serde_json::json;

pub mod postgres_read;
pub mod postgres_write;

#[derive(Clone)]
pub struct Postgres {
    pub pool: sqlx::PgPool,
}
#[async_trait]
impl AuditRepository for Postgres {
    async fn reserve(&self, e: Operation) -> Result<()> {
        sqlx::query("INSERT INTO platform_audit.flare_operation_logs(request_id,tenant_id,actor_id,actor_name,method,path,ip,status,duration_ms) VALUES($1,$2,$3,$4,$5,$6,$7,0,0)")
            .bind(e.request_id)
            .bind(e.tenant_id)
            .bind(e.actor_id)
            .bind(e.actor_name)
            .bind(e.method)
            .bind(e.path)
            .bind(e.ip)
            .execute(&self.pool)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(())
    }
    async fn complete(&self, r: Completion) -> Result<()> {
        // Append-only: the completion is its own row, joined to the log when it is read.
        let n=sqlx::query("INSERT INTO platform_audit.flare_operation_completions(request_id,status,duration_ms,actor_id,actor_name,tenant_id) SELECT l.request_id,$2,$3,$4,$5,$6 FROM platform_audit.flare_operation_logs l WHERE l.request_id=$1 ON CONFLICT DO NOTHING")
            .bind(r.request_id)
            .bind(r.status)
            .bind(r.duration_ms)
            .bind(r.actor_id)
            .bind(r.actor_name)
            .bind(r.tenant_id)
            .execute(&self.pool)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?.rows_affected();
        if n == 0 {
            return Err(flare_admin_kernel::Error::Conflict(
                "error.audit.complete".into(),
            ));
        }
        Ok(())
    }
}
#[async_trait]
impl AuditReadModel for Postgres {
    async fn list(&self, scope: Scope, p: AuditFilter) -> Result<Value> {
        let page = p.page.unwrap_or(1).clamp(1, 1_000_000);
        let size = p.page_size.unwrap_or(20).clamp(1, 100);
        let q = format!("%{}%", p.keyword.unwrap_or_default());
        // $1 = TRUE lists every tenant; otherwise $2 is the tenant (NULL = platform-level rows).
        let (all, tenant) = match scope {
            Scope::All => (true, None),
            Scope::Tenant(t) => (false, t),
        };
        const WHERE: &str = "($1 OR tenant_id IS NOT DISTINCT FROM $2) AND (actor_name ILIKE $3 OR path ILIKE $3 OR request_id ILIKE $3) AND ($4::integer IS NULL OR status=$4)";
        let total: i64 = sqlx::query_scalar(&format!(
            "SELECT count(*) FROM platform_audit.operation_log_entries WHERE {WHERE}"
        ))
        .bind(all)
        .bind(&tenant)
        .bind(&q)
        .bind(p.status)
        .fetch_one(&self.pool)
        .await
        .map_err(flare_admin_kernel::persistence::map_error)?;
        let items: Vec<Value> = sqlx::query_scalar(&format!(
            "SELECT to_jsonb(l) FROM platform_audit.operation_log_entries l WHERE {WHERE} ORDER BY created_at DESC,id DESC LIMIT $5 OFFSET $6"
        ))
        .bind(all)
        .bind(&tenant)
        .bind(&q)
        .bind(p.status)
        .bind(size)
        .bind((page - 1) * size)
        .fetch_all(&self.pool)
        .await
        .map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
    }
}
