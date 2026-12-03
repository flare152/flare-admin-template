use crate::{
    domain::read_repo::AnnouncementReadModel,
    domain::write_repo::AnnouncementRepository,
    domain::{Announcement, Audience, Level},
};
use async_trait::async_trait;
use flare_admin_kernel::persistence::map_error;
use flare_admin_kernel::{
    Error, InTx, Page, Result,
    fault::{Fault, FaultKind},
};
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};

#[derive(Clone)]
pub struct Postgres {
    pub pool: sqlx::PgPool,
}
const COLUMNS: &str =
    "id,title,body,level,audience,starts_at,ends_at,is_active,created_by,created_at,updated_at";
fn from_row(row: &PgRow) -> Result<Announcement> {
    let level: String = row.get("level");
    let audience: Value = row.get("audience");
    Ok(Announcement {
        id: row.get("id"),
        title: row.get("title"),
        body: row.get("body"),
        level: Level::parse(&level)?,
        audience: serde_json::from_value::<Audience>(audience)
            .map_err(|_| Fault::new(FaultKind::Unavailable, "error.im.projection.payload"))?,
        starts_at: row.get("starts_at"),
        ends_at: row.get("ends_at"),
        is_active: row.get("is_active"),
        created_by: row.get("created_by"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    })
}
#[async_trait]
impl AnnouncementRepository for Postgres {
    async fn upsert(&self, a: &Announcement) -> Result<Announcement> {
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        let id: String = if a.id.is_empty() {
            sqlx::query_scalar("SELECT nextval('sq_global_numeric_id')::text")
                .fetch_one(&mut *tx)
                .await
                .map_err(map_error)?
        } else {
            a.id.clone()
        };
        let audience = serde_json::to_value(&a.audience).unwrap_or_default();
        sqlx::query(
            "INSERT INTO platform_notices.notices(id,title,body,level,audience,starts_at,ends_at,is_active,created_by,created_at,updated_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT(id) DO UPDATE SET title=EXCLUDED.title,body=EXCLUDED.body,level=EXCLUDED.level,\
             audience=EXCLUDED.audience,starts_at=EXCLUDED.starts_at,ends_at=EXCLUDED.ends_at,is_active=EXCLUDED.is_active,updated_at=EXCLUDED.updated_at",
        )
        .bind(&id)
        .bind(&a.title)
        .bind(&a.body)
        .bind(a.level.as_str())
        .bind(&audience)
        .bind(a.starts_at)
        .bind(a.ends_at)
        .bind(a.is_active)
        .bind(&a.created_by)
        .bind(a.created_at)
        .bind(a.updated_at)
        .execute(&mut *tx)
        .await
        .map_err(map_error)?;
        audit_in(&mut tx, &a.audience, &id, "save").await?;
        let row = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM platform_notices.notices WHERE id=$1"
        ))
        .bind(&id)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_error)?;
        let saved = from_row(&row)?;
        tx.commit().await.map_err(map_error)?;
        Ok(saved)
    }
    async fn delete(&self, id: &str) -> Result<()> {
        let mut tx = self.pool.begin().await.map_err(map_error)?;
        let row = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM platform_notices.notices WHERE id=$1 FOR UPDATE"
        ))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_error)?
        .ok_or(Error::NotFound)?;
        let current = from_row(&row)?;
        let n = sqlx::query("DELETE FROM platform_notices.notices WHERE id=$1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(map_error)?
            .rows_affected();
        if n == 0 {
            return Err(Error::NotFound);
        }
        audit_in(&mut tx, &current.audience, id, "delete").await?;
        tx.commit().await.map_err(map_error)
    }
    async fn get(&self, id: &str) -> Result<Option<Announcement>> {
        AnnouncementReadModel::get(self, id).await
    }
}
async fn audit_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    audience: &Audience,
    id: &str,
    action: &str,
) -> Result<()> {
    use flare_admin_audit::api::{jobs, transaction};
    let tx = &mut InTx::of(tx);
    if transaction::WriteContext::capture().is_some() {
        // Global management action, not permission for each recipient to inspect
        // the complete audience or platform employee's request.
        transaction::record_current(tx, None, None, "announcement", id, action).await
    } else if let Audience::Tenants(tenants) = audience {
        for tenant in tenants {
            jobs::effect(
                tx,
                Some(tenant),
                None,
                "announcement",
                id,
                action,
                "committed",
            )
            .await?;
        }
        Ok(())
    } else {
        jobs::effect(tx, None, None, "announcement", id, action, "committed").await
    }
}
#[async_trait]
impl AnnouncementReadModel for Postgres {
    async fn list(&self, p: Page) -> Result<Value> {
        let (page, size) = p.bounds();
        let keyword = format!("%{}%", p.keyword.unwrap_or_default().trim());
        let total: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM platform_notices.notices WHERE title ILIKE $1 OR body ILIKE $1",
        )
        .bind(&keyword)
        .fetch_one(&self.pool)
        .await
        .map_err(map_error)?;
        let items = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM platform_notices.notices WHERE title ILIKE $1 OR body ILIKE $1 ORDER BY created_at DESC,id DESC LIMIT $2 OFFSET $3"
        ))
        .bind(&keyword)
        .bind(size)
        .bind((page - 1) * size)
        .fetch_all(&self.pool)
        .await
        .map_err(map_error)?
        .iter()
        .map(from_row)
        .collect::<Result<Vec<_>>>()?;
        Ok(json!({"items": items, "total": total, "page": page, "page_size": size}))
    }
    async fn get(&self, id: &str) -> Result<Option<Announcement>> {
        sqlx::query(&format!(
            "SELECT {COLUMNS} FROM platform_notices.notices WHERE id=$1"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_error)?
        .as_ref()
        .map(from_row)
        .transpose()
    }
    async fn exists_for(&self, tenant: &str, title: &str) -> Result<bool> {
        let n: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM platform_notices.notices WHERE is_active AND title=$2 AND jsonb_typeof(audience)='array' AND audience ? $1",
        )
        .bind(tenant)
        .bind(title)
        .fetch_one(&self.pool)
        .await
        .map_err(map_error)?;
        Ok(n > 0)
    }
    async fn visible(&self, tenant: Option<&str>, now: i64) -> Result<Vec<Announcement>> {
        // audience is either the JSON string "*" or a JSON array of tenant ids.
        sqlx::query(&format!(
            "SELECT {COLUMNS} FROM platform_notices.notices WHERE is_active AND (starts_at IS NULL OR starts_at<=$1) AND (ends_at IS NULL OR ends_at>$1) \
             AND (audience='\"*\"'::jsonb OR ($2::text IS NOT NULL AND jsonb_typeof(audience)='array' AND audience ? $2)) \
             ORDER BY CASE level WHEN 'critical' THEN 0 WHEN 'warning' THEN 1 ELSE 2 END,created_at DESC LIMIT 20"
        ))
        .bind(now)
        .bind(tenant)
        .fetch_all(&self.pool)
        .await
        .map_err(map_error)?
        .iter()
        .map(from_row)
        .collect()
    }
}
