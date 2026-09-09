use crate::{application::*, domain::Dictionary};
use async_trait::async_trait;
use flare_kernel::Error;
use flare_kernel::{Page, Result, TenantId};
use serde_json::Value;
use serde_json::json;
#[derive(Clone)]
pub struct Postgres {
    pub pool: sqlx::PgPool,
}
#[async_trait]
impl DictionaryRepository for Postgres {
    async fn save(&self, t: &TenantId, id: Option<String>, entity: Dictionary) -> Result<String> {
        let b = entity.data();
        let t = t.as_str();
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(flare_persistence::map_error)?;
        let id = if let Some(id) = id {
            let count=sqlx::query("UPDATE flare_dictionaries SET code=$3,name=$4,description=$5,is_active=$6,updated_at=ms_now() WHERE tenant_id=$1 AND id=$2")
            .bind(t)
            .bind(&id)
            .bind(b.code.trim())
            .bind(b.name.trim())
            .bind(&b.description)
            .bind(b.is_active)
            .execute(&mut *tx)
            .await
            .map_err(flare_persistence::map_error)?.rows_affected();
            if count == 0 {
                return Err(Error::missing());
            }
            id
        } else {
            sqlx::query_scalar("INSERT INTO flare_dictionaries(tenant_id,code,name,description,is_active) VALUES($1,$2,$3,$4,$5) RETURNING id")
            .bind(t)
            .bind(b.code.trim())
            .bind(b.name.trim())
            .bind(&b.description)
            .bind(b.is_active)
            .fetch_one(&mut *tx)
            .await
            .map_err(flare_persistence::map_error)?
        };
        sqlx::query("DELETE FROM flare_dictionary_items WHERE tenant_id=$1 AND dictionary_id=$2")
            .bind(t)
            .bind(&id)
            .execute(&mut *tx)
            .await
            .map_err(flare_persistence::map_error)?;
        for i in &b.items {
            sqlx::query("INSERT INTO flare_dictionary_items(tenant_id,dictionary_id,label,value,sort_order,is_active) VALUES($1,$2,$3,$4,$5,$6)")
            .bind(t)
            .bind(&id)
            .bind(i.label.trim())
            .bind(i.value.trim())
            .bind(i.sort_order)
            .bind(i.is_active)
            .execute(&mut *tx)
            .await
            .map_err(flare_persistence::map_error)?;
        }
        tx.commit().await.map_err(flare_persistence::map_error)?;
        Ok(id)
    }
    async fn delete(&self, t: &TenantId, id: &str) -> Result<()> {
        if sqlx::query("DELETE FROM flare_dictionaries WHERE tenant_id=$1 AND id=$2")
            .bind(t.as_str())
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(flare_persistence::map_error)?
            .rows_affected()
            == 0
        {
            return Err(Error::missing());
        }
        Ok(())
    }
}
#[async_trait]
impl DictionaryReadModel for Postgres {
    async fn list(&self, t: &TenantId, p: Page) -> Result<Value> {
        let t = t.as_str();
        let (page, size) = p.bounds();
        let q = format!("%{}%", p.keyword.unwrap_or_default());
        let total:i64=sqlx::query_scalar("SELECT count(*) FROM flare_dictionaries WHERE tenant_id=$1 AND (name ILIKE $2 OR code ILIKE $2)")
            .bind(t)
            .bind(&q)
            .fetch_one(&self.pool)
            .await
            .map_err(flare_persistence::map_error)?;
        let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(d) || jsonb_build_object('item_count',(SELECT count(*) FROM flare_dictionary_items i WHERE i.dictionary_id=d.id)) FROM flare_dictionaries d WHERE tenant_id=$1 AND (name ILIKE $2 OR code ILIKE $2) ORDER BY created_at DESC,id DESC LIMIT $3 OFFSET $4")
            .bind(t)
            .bind(q)
            .bind(size)
            .bind((page-1)*size)
            .fetch_all(&self.pool)
            .await
            .map_err(flare_persistence::map_error)?;
        Ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
    }
    async fn detail(&self, t: &TenantId, id: &str, by_code: bool) -> Result<Value> {
        let t = t.as_str();
        let query = if by_code {
            "SELECT to_jsonb(d)||jsonb_build_object('items',COALESCE((SELECT jsonb_agg(to_jsonb(i) ORDER BY i.sort_order,i.id) FROM flare_dictionary_items i WHERE i.dictionary_id=d.id AND i.is_active),'[]'::jsonb)) FROM flare_dictionaries d WHERE tenant_id=$1 AND code=$2 AND is_active"
        } else {
            "SELECT to_jsonb(d)||jsonb_build_object('items',COALESCE((SELECT jsonb_agg(to_jsonb(i) ORDER BY i.sort_order,i.id) FROM flare_dictionary_items i WHERE i.dictionary_id=d.id),'[]'::jsonb)) FROM flare_dictionaries d WHERE tenant_id=$1 AND id=$2"
        };
        let row: Value = sqlx::query_scalar(query)
            .bind(t)
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(flare_persistence::map_error)?
            .ok_or_else(Error::missing)?;
        Ok(row)
    }
    async fn count(&self, t: &TenantId) -> Result<i64> {
        sqlx::query_scalar("SELECT count(*) FROM flare_dictionaries WHERE tenant_id=$1")
            .bind(t.as_str())
            .fetch_one(&self.pool)
            .await
            .map_err(flare_persistence::map_error)
    }
}
