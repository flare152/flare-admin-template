use crate::domain::identity::*;
use flare_admin_kernel::Result;
use serde_json::Value;
pub struct QueryHandler<R, J> {
    pub read: R,
    pub tokens: J,
}
impl<R: IdentityReadModel, J: TokenProvider> QueryHandler<R, J> {
    pub async fn authenticate(&self, token: &str) -> Result<Actor> {
        let c = self.tokens.validate(token)?;
        let a = self.read.session(token, &c).await?;
        crate::domain::identity::validate_identity(&a, &c)?;
        Ok(a)
    }
    pub async fn profile(&self, a: &Actor) -> Result<Value> {
        self.read.profile(a).await
    }
}
