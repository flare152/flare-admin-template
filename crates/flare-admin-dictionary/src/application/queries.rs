use super::*;
pub struct QueryHandler<R>(pub R);
impl<R: DictionaryReadModel> QueryHandler<R> {
    pub async fn list(&self, t: &TenantId, p: DictionaryFilter) -> Result<Value> {
        if p.uncategorized && p.category_id.is_some() {
            return Err(flare_admin_kernel::Error::bad("不能同时筛选分类与未分类"));
        }
        if let Some(id) = &p.category_id {
            TenantId::new(id)?;
        }
        self.0.list(t, p).await
    }
    pub async fn detail(&self, t: &TenantId, id: &str, by_code: bool) -> Result<Value> {
        self.0.detail(t, id, by_code).await
    }
    pub async fn options(&self, t: &TenantId, code: &str) -> Result<Vec<DictionaryOption>> {
        self.0.options(t, code).await
    }
    pub async fn count(&self, t: &TenantId) -> Result<i64> {
        self.0.count(t).await
    }
}

impl<R: CategoryReadModel> QueryHandler<R> {
    pub async fn categories(&self, t: &TenantId) -> Result<Value> {
        self.0.categories(t).await
    }
}
