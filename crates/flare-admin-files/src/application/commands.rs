use super::*;
pub struct UploadFile {
    pub tenant: TenantId,
    pub actor: String,
    pub name: String,
    pub bytes: Vec<u8>,
}
pub struct CommandHandler<R>(pub R);
impl<R: FileRepository> CommandHandler<R> {
    pub async fn upload(&self, c: UploadFile) -> Result<String> {
        let file = FileAsset::upload(c.name, c.bytes)?;
        self.0.insert(&c.tenant, &c.actor, file).await
    }
    pub async fn rename(&self, t: &TenantId, id: &str, name: String) -> Result<()> {
        self.0.rename(t, id, FileName::new(name)?).await
    }
    pub async fn delete(&self, t: &TenantId, id: &str) -> Result<()> {
        self.0.delete(t, id).await
    }
}
