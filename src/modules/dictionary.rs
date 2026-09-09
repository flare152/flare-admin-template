use crate::{
    AppState,
    error::{ApiError, ApiResult, ok, required},
    guard::Actor,
};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
#[derive(Deserialize, Default)]
pub struct Page {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub keyword: Option<String>,
}
impl Page {
    pub fn bounds(&self) -> (i64, i64) {
        (
            self.page.unwrap_or(1).clamp(1, 1_000_000),
            self.page_size.unwrap_or(20).clamp(1, 100),
        )
    }
}
#[derive(Deserialize)]
pub struct Item {
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default = "yes")]
    pub is_active: bool,
}
fn yes() -> bool {
    true
}
#[derive(Deserialize)]
pub struct Input {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "yes")]
    pub is_active: bool,
    #[serde(default)]
    pub items: Vec<Item>,
}
fn validate(b: &Input) -> Result<(), ApiError> {
    required(&b.code, "字典编码", 64)?;
    required(&b.name, "字典名称", 128)?;
    if !b
        .code
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    {
        return Err(ApiError::bad("编码仅支持字母、数字、下划线和短横线"));
    }
    if b.items.len() > 200 || b.description.chars().count() > 1000 {
        return Err(ApiError::bad("字典最多 200 项，说明最多 1000 字"));
    }
    let mut values = std::collections::HashSet::new();
    for i in &b.items {
        required(&i.label, "字典标签", 128)?;
        required(&i.value, "字典值", 128)?;
        if !values.insert(i.value.trim()) {
            return Err(ApiError::bad("字典值不能重复"));
        }
    }
    Ok(())
}
pub async fn list(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Query(p): Query<Page>,
) -> ApiResult {
    let t = a.tenant()?;
    let (page, size) = p.bounds();
    let q = format!("%{}%", p.keyword.unwrap_or_default());
    let total:i64=sqlx::query_scalar("SELECT count(*) FROM sys_dictionaries WHERE tenant_id=$1 AND (name ILIKE $2 OR code ILIKE $2)").bind(t).bind(&q).fetch_one(&s.pool).await?;
    let items:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(d) || jsonb_build_object('item_count',(SELECT count(*) FROM sys_dictionary_items i WHERE i.dictionary_id=d.id)) FROM sys_dictionaries d WHERE tenant_id=$1 AND (name ILIKE $2 OR code ILIKE $2) ORDER BY created_at DESC,id DESC LIMIT $3 OFFSET $4").bind(t).bind(q).bind(size).bind((page-1)*size).fetch_all(&s.pool).await?;
    ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
}
async fn load(s: &AppState, t: &str, id: &str, by_code: bool) -> ApiResult {
    let query = if by_code {
        "SELECT to_jsonb(d)||jsonb_build_object('items',COALESCE((SELECT jsonb_agg(to_jsonb(i) ORDER BY i.sort_order,i.id) FROM sys_dictionary_items i WHERE i.dictionary_id=d.id AND i.is_active),'[]'::jsonb)) FROM sys_dictionaries d WHERE tenant_id=$1 AND code=$2 AND is_active"
    } else {
        "SELECT to_jsonb(d)||jsonb_build_object('items',COALESCE((SELECT jsonb_agg(to_jsonb(i) ORDER BY i.sort_order,i.id) FROM sys_dictionary_items i WHERE i.dictionary_id=d.id),'[]'::jsonb)) FROM sys_dictionaries d WHERE tenant_id=$1 AND id=$2"
    };
    let row: Value = sqlx::query_scalar(query)
        .bind(t)
        .bind(id)
        .fetch_optional(&s.pool)
        .await?
        .ok_or_else(ApiError::missing)?;
    ok(row)
}
pub async fn detail(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    load(&s, a.tenant()?, &id, false).await
}
pub async fn by_code(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(code): Path<String>,
) -> ApiResult {
    load(&s, a.tenant()?, &code, true).await
}
async fn write(s: &AppState, a: &Actor, id: Option<String>, b: Input) -> ApiResult {
    validate(&b)?;
    let t = a.tenant()?;
    let mut tx = s.pool.begin().await?;
    let id = if let Some(id) = id {
        let count=sqlx::query("UPDATE sys_dictionaries SET code=$3,name=$4,description=$5,is_active=$6,updated_at=ms_now() WHERE tenant_id=$1 AND id=$2").bind(t).bind(&id).bind(b.code.trim()).bind(b.name.trim()).bind(&b.description).bind(b.is_active).execute(&mut *tx).await?.rows_affected();
        if count == 0 {
            return Err(ApiError::missing());
        }
        id
    } else {
        sqlx::query_scalar("INSERT INTO sys_dictionaries(tenant_id,code,name,description,is_active) VALUES($1,$2,$3,$4,$5) RETURNING id").bind(t).bind(b.code.trim()).bind(b.name.trim()).bind(&b.description).bind(b.is_active).fetch_one(&mut *tx).await?
    };
    sqlx::query("DELETE FROM sys_dictionary_items WHERE tenant_id=$1 AND dictionary_id=$2")
        .bind(t)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    for i in b.items {
        sqlx::query("INSERT INTO sys_dictionary_items(tenant_id,dictionary_id,label,value,sort_order,is_active) VALUES($1,$2,$3,$4,$5,$6)").bind(t).bind(&id).bind(i.label.trim()).bind(i.value.trim()).bind(i.sort_order).bind(i.is_active).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    load(s, t, &id, false).await
}
pub async fn create(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Json(b): Json<Input>,
) -> ApiResult {
    write(&s, &a, None, b).await
}
pub async fn update(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Json(b): Json<Input>,
) -> ApiResult {
    write(&s, &a, Some(id), b).await
}
pub async fn delete(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    if sqlx::query("DELETE FROM sys_dictionaries WHERE tenant_id=$1 AND id=$2")
        .bind(a.tenant()?)
        .bind(id)
        .execute(&s.pool)
        .await?
        .rows_affected()
        == 0
    {
        return Err(ApiError::missing());
    }
    ok(json!("ok"))
}
