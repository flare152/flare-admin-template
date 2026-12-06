use super::*;
use crate::domain::Input;
use flare_admin_kernel::Error;
pub struct CommandHandler<R>(pub R);
impl<R: AssetRepository> CommandHandler<R> {
    pub async fn create(&self, tenant: &TenantId, input: Input) -> Result<String> {
        self.0.create(tenant, Asset::create(input)?).await
    }
    pub async fn update(
        &self,
        tenant: &TenantId,
        id: &str,
        revision: i64,
        input: Input,
    ) -> Result<()> {
        validate_revision(revision)?;
        self.0
            .update(tenant, id, revision, Asset::create(input)?)
            .await
    }
    pub async fn delete(&self, tenant: &TenantId, id: &str, revision: i64) -> Result<()> {
        validate_revision(revision)?;
        self.0.delete(tenant, id, revision).await
    }
}
fn validate_revision(revision: i64) -> Result<()> {
    if revision < 1 {
        Err(Error::bad("记录版本无效"))
    } else {
        Ok(())
    }
}
