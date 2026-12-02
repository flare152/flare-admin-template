//! Tenant use cases: thin over the aggregate's repository, which authorizes the actor and
//! commits each write with its effects in one transaction.
use crate::application::commands::{CreateTenantCommand, UpdateTenantCommand};
use crate::domain::read_repo::TenantReadModel;
use crate::domain::write_repo::TenantRepository;
use flare_admin_iam::api::Actor;
use flare_admin_kernel::Result;
use serde_json::Value;

pub struct TenantCommandHandler<R>(pub R);
impl<R: TenantRepository> TenantCommandHandler<R> {
    /// Tenant and owner together; replayed by `key`.
    pub async fn create(
        &self,
        actor: &Actor,
        key: &str,
        command: CreateTenantCommand,
    ) -> Result<Value> {
        self.0.create_tenant(actor, key, command.into()).await
    }
    pub async fn update(
        &self,
        actor: &Actor,
        tenant: &str,
        command: UpdateTenantCommand,
    ) -> Result<Value> {
        self.0.update_tenant(actor, tenant, command.into()).await
    }
}

pub struct TenantQueryHandler<M>(pub M);
impl<M: TenantReadModel> TenantQueryHandler<M> {
    pub async fn list(
        &self,
        actor: &Actor,
        keyword: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Value> {
        self.0.tenants(actor, keyword, limit, offset).await
    }
    pub async fn get(&self, actor: &Actor, tenant: &str) -> Result<Value> {
        self.0.tenant(actor, tenant).await
    }
}
