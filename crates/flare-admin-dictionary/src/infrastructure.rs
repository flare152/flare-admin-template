use crate::{
    application::*,
    domain::{Category, Dictionary},
};
use async_trait::async_trait;
use flare_admin_kernel::Error;
use flare_admin_kernel::{Result, TenantId};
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
            .map_err(flare_admin_kernel::persistence::map_error)?;
        let id = if let Some(id) = id {
            let count=sqlx::query("UPDATE platform_dictionary.flare_dictionaries SET code=$3,name=$4,description=$5,is_active=$6,category_id=$7,name_i18n=$8,description_i18n=$9,updated_at=ms_now() WHERE tenant_id=$1 AND id=$2")
            .bind(t)
            .bind(&id)
            .bind(b.code.trim())
            .bind(b.name.trim())
            .bind(&b.description)
            .bind(b.is_active)
            .bind(&b.category_id)
            .bind(serde_json::json!(b.name_i18n))
            .bind(serde_json::json!(b.description_i18n))
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?.rows_affected();
            if count == 0 {
                return Err(Error::missing());
            }
            id
        } else {
            sqlx::query_scalar("INSERT INTO platform_dictionary.flare_dictionaries(tenant_id,code,name,description,is_active,category_id,name_i18n,description_i18n) VALUES($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id")
            .bind(t)
            .bind(b.code.trim())
            .bind(b.name.trim())
            .bind(&b.description)
            .bind(b.is_active)
            .bind(&b.category_id)
            .bind(serde_json::json!(b.name_i18n))
            .bind(serde_json::json!(b.description_i18n))
            .fetch_one(&mut *tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?
        };
        sqlx::query("DELETE FROM platform_dictionary.flare_dictionary_items WHERE tenant_id=$1 AND dictionary_id=$2")
            .bind(t)
            .bind(&id)
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        for i in &b.items {
            sqlx::query("INSERT INTO platform_dictionary.flare_dictionary_items(tenant_id,dictionary_id,label,value,sort_order,is_active,label_i18n) VALUES($1,$2,$3,$4,$5,$6,$7)")
            .bind(t)
            .bind(&id)
            .bind(i.label.trim())
            .bind(i.value.trim())
            .bind(i.sort_order)
            .bind(i.is_active)
            .bind(serde_json::json!(i.label_i18n))
            .execute(&mut *tx)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        }
        tx.commit()
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(id)
    }
    async fn delete(&self, t: &TenantId, id: &str) -> Result<()> {
        if sqlx::query(
            "DELETE FROM platform_dictionary.flare_dictionaries WHERE tenant_id=$1 AND id=$2",
        )
        .bind(t.as_str())
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(flare_admin_kernel::persistence::map_error)?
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
    async fn list(&self, t: &TenantId, p: DictionaryFilter) -> Result<Value> {
        let t = t.as_str();
        let (page, size) = flare_admin_kernel::Page {
            page: p.page,
            page_size: p.page_size,
            keyword: None,
        }
        .bounds();
        let q = format!("%{}%", p.keyword.unwrap_or_default());
        let total:i64=sqlx::query_scalar("SELECT count(*) FROM platform_dictionary.flare_dictionaries WHERE tenant_id=$1 AND (name ILIKE $2 OR code ILIKE $2 OR EXISTS (SELECT 1 FROM jsonb_each_text(name_i18n) tr WHERE tr.value ILIKE $2)) AND ($3::text IS NULL OR category_id=$3) AND (NOT $4 OR category_id IS NULL)")
            .bind(t)
            .bind(&q)
            .bind(&p.category_id)
            .bind(p.uncategorized)
            .fetch_one(&self.pool)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(d) || jsonb_build_object('item_count',(SELECT count(*) FROM platform_dictionary.flare_dictionary_items i WHERE i.tenant_id=d.tenant_id AND i.dictionary_id=d.id)) FROM platform_dictionary.flare_dictionaries d WHERE tenant_id=$1 AND (name ILIKE $2 OR code ILIKE $2 OR EXISTS (SELECT 1 FROM jsonb_each_text(name_i18n) tr WHERE tr.value ILIKE $2)) AND ($3::text IS NULL OR category_id=$3) AND (NOT $4 OR category_id IS NULL) ORDER BY created_at DESC,id DESC LIMIT $5 OFFSET $6")
            .bind(t)
            .bind(q)
            .bind(&p.category_id)
            .bind(p.uncategorized)
            .bind(size)
            .bind((page-1)*size)
            .fetch_all(&self.pool)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
    }
    async fn detail(&self, t: &TenantId, id: &str, by_code: bool) -> Result<Value> {
        let t = t.as_str();
        let query = if by_code {
            "SELECT to_jsonb(d)||jsonb_build_object('items',COALESCE((SELECT jsonb_agg(to_jsonb(i) ORDER BY i.sort_order,i.id) FROM platform_dictionary.flare_dictionary_items i WHERE i.tenant_id=d.tenant_id AND i.dictionary_id=d.id AND i.is_active),'[]'::jsonb)) FROM platform_dictionary.flare_dictionaries d WHERE tenant_id=$1 AND code=$2 AND is_active"
        } else {
            "SELECT to_jsonb(d)||jsonb_build_object('items',COALESCE((SELECT jsonb_agg(to_jsonb(i) ORDER BY i.sort_order,i.id) FROM platform_dictionary.flare_dictionary_items i WHERE i.tenant_id=d.tenant_id AND i.dictionary_id=d.id),'[]'::jsonb)) FROM platform_dictionary.flare_dictionaries d WHERE tenant_id=$1 AND id=$2"
        };
        let row: Value = sqlx::query_scalar(query)
            .bind(t)
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(flare_admin_kernel::persistence::map_error)?
            .ok_or_else(Error::missing)?;
        Ok(row)
    }
    async fn options(&self, t: &TenantId, code: &str) -> Result<Vec<DictionaryOption>> {
        let data = self.detail(t, code, true).await?;
        Ok(data["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| DictionaryOption {
                label: item["label"].as_str().unwrap_or_default().to_owned(),
                label_i18n: serde_json::from_value(item["label_i18n"].clone()).unwrap_or_default(),
                value: item["value"].as_str().unwrap_or_default().to_owned(),
            })
            .collect())
    }
    async fn count(&self, t: &TenantId) -> Result<i64> {
        sqlx::query_scalar(
            "SELECT count(*) FROM platform_dictionary.flare_dictionaries WHERE tenant_id=$1",
        )
        .bind(t.as_str())
        .fetch_one(&self.pool)
        .await
        .map_err(flare_admin_kernel::persistence::map_error)
    }
}

#[async_trait]
impl CategoryRepository for Postgres {
    async fn save_category(
        &self,
        t: &TenantId,
        id: Option<String>,
        entity: Category,
    ) -> Result<String> {
        let b = entity.data();
        if let Some(id) = id {
            let n = sqlx::query("UPDATE platform_dictionary.flare_dictionary_categories SET code=$3,name=$4,sort_order=$5,name_i18n=$6 WHERE tenant_id=$1 AND id=$2")
                .bind(t.as_str()).bind(&id).bind(&b.code).bind(b.name.trim()).bind(b.sort_order).bind(serde_json::json!(b.name_i18n))
                .execute(&self.pool).await.map_err(flare_admin_kernel::persistence::map_error)?.rows_affected();
            if n == 0 {
                return Err(Error::missing());
            }
            Ok(id)
        } else {
            sqlx::query_scalar("INSERT INTO platform_dictionary.flare_dictionary_categories(tenant_id,code,name,sort_order,name_i18n) VALUES($1,$2,$3,$4,$5) RETURNING id")
                .bind(t.as_str()).bind(&b.code).bind(b.name.trim()).bind(b.sort_order).bind(serde_json::json!(b.name_i18n))
                .fetch_one(&self.pool).await.map_err(flare_admin_kernel::persistence::map_error)
        }
    }
    async fn delete_category(&self, t: &TenantId, id: &str) -> Result<()> {
        let n = sqlx::query("DELETE FROM platform_dictionary.flare_dictionary_categories WHERE tenant_id=$1 AND id=$2")
            .bind(t.as_str())
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| {
                if matches!(&e, sqlx::Error::Database(d) if d.is_foreign_key_violation()) {
                    Error::Conflict("分类仍有字典，请先移动字典后再删除".into())
                } else {
                    flare_admin_kernel::persistence::map_error(e)
                }
            })?
            .rows_affected();
        if n == 0 {
            return Err(Error::missing());
        }
        Ok(())
    }
}
#[async_trait]
impl CategoryReadModel for Postgres {
    async fn categories(&self, t: &TenantId) -> Result<Value> {
        let rows: Vec<Value> = sqlx::query_scalar("SELECT to_jsonb(c)||jsonb_build_object('dictionary_count',(SELECT count(*) FROM platform_dictionary.flare_dictionaries d WHERE d.tenant_id=c.tenant_id AND d.category_id=c.id)) FROM platform_dictionary.flare_dictionary_categories c WHERE c.tenant_id=$1 ORDER BY c.sort_order,c.id")
            .bind(t.as_str()).fetch_all(&self.pool).await.map_err(flare_admin_kernel::persistence::map_error)?;
        Ok(json!(rows))
    }
}
