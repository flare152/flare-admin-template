mod authorization_snapshot;

use crate::domain::Actor;
use crate::domain::read_repo::IdentityReadModel;
use flare_admin_kernel::Result;
use serde_json::Value;
pub struct QueryHandler<R> {
    pub read: R,
}
impl<R: IdentityReadModel> QueryHandler<R> {
    pub async fn profile(&self, a: &Actor) -> Result<Value> {
        self.read.profile(a).await
    }
}
