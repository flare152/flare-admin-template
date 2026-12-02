use super::*;
use crate::domain::Input;
pub struct SaveDictionary {
    pub tenant: TenantId,
    pub id: Option<String>,
    pub input: Input,
}
pub struct CommandHandler<R>(pub R);
impl<R: DictionaryRepository> CommandHandler<R> {
    pub async fn save(&self, c: SaveDictionary) -> Result<String> {
        let entity = Dictionary::create(c.input)?;
        self.0.save(&c.tenant, c.id, entity).await
    }
    pub async fn delete(&self, t: &TenantId, id: &str) -> Result<()> {
        self.0.delete(t, id).await
    }
}

impl<R: CategoryRepository> CommandHandler<R> {
    pub async fn save_category(
        &self,
        t: &TenantId,
        id: Option<String>,
        input: crate::domain::CategoryInput,
    ) -> Result<String> {
        self.0.save_category(t, id, Category::create(input)?).await
    }
    pub async fn delete_category(&self, t: &TenantId, id: &str) -> Result<()> {
        self.0.delete_category(t, id).await
    }
}
