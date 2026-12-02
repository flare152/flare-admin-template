use crate::application::*;
use crate::domain::{Completion, Operation};
use async_trait::async_trait;
use flare_admin_kernel::Result;
use serde_json::Value;
use serde_json::json;
#[derive(Clone)]
pub struct Postgres {
    pub pool: sqlx::PgPool,
}
#[async_trait]
impl AuditRepository for Postgres {
    async fn reserve(&self, e: Operation) -> Result<()> {
        sqlx::query("INSERT INTO flare_operation_logs(request_id,tenant_id,actor_id,actor_name,method,path,ip,status,duration_ms) VALUES($1,$2,$3,$4,$5,$6,$7,0,0)")
            .bind(e.request_id)
            .bind(e.tenant_id)
            .bind(e.actor_id)
            .bind(e.actor_name)
            .bind(e.method)
            .bind(e.path)
            .bind(e.ip)
            .execute(&self.pool)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        Ok(())
    }
    async fn complete(&self, r: Completion) -> Result<()> {
        let n=sqlx::query("UPDATE flare_operation_logs SET status=$2,duration_ms=$3,actor_id=COALESCE($4,actor_id),actor_name=COALESCE($5,actor_name),tenant_id=COALESCE($6,tenant_id) WHERE request_id=$1 AND status=0")
            .bind(r.request_id)
            .bind(r.status)
            .bind(r.duration_ms)
            .bind(r.actor_id)
            .bind(r.actor_name)
            .bind(r.tenant_id)
            .execute(&self.pool)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?.rows_affected();
        if n == 0 {
            return Err(flare_admin_kernel::Error::Conflict(
                "操作已完成或不存在".into(),
            ));
        }
        Ok(())
    }
}
#[async_trait]
impl AuditReadModel for Postgres {
    async fn list(&self, tenant: Option<&str>, p: queries::Filter) -> Result<Value> {
        let page = p.page.unwrap_or(1).clamp(1, 1_000_000);
        let size = p.page_size.unwrap_or(20).clamp(1, 100);
        let q = format!("%{}%", p.keyword.unwrap_or_default());
        let total:i64=sqlx::query_scalar("SELECT count(*) FROM flare_operation_logs WHERE tenant_id IS NOT DISTINCT FROM $1 AND (actor_name ILIKE $2 OR path ILIKE $2 OR request_id ILIKE $2) AND ($3::integer IS NULL OR status=$3)")
            .bind(tenant)
            .bind(&q)
            .bind(p.status)
            .fetch_one(&self.pool)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(l) FROM flare_operation_logs l WHERE tenant_id IS NOT DISTINCT FROM $1 AND (actor_name ILIKE $2 OR path ILIKE $2 OR request_id ILIKE $2) AND ($3::integer IS NULL OR status=$3) ORDER BY created_at DESC,id DESC LIMIT $4 OFFSET $5")
            .bind(tenant)
            .bind(q)
            .bind(p.status)
            .bind(size)
            .bind((page-1)*size)
            .fetch_all(&self.pool)
            .await
            .map_err(flare_admin_kernel::infrastructure::map_error)?;
        Ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
    }
}
