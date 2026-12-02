use crate::{
    AppState,
    error::{ApiResult, ok},
    interface::http::guard::access::Actor,
};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
};
use flare_admin_kernel::api::scheduler::{
    application::{
        commands::{CommandHandler, SaveJob},
        queries::QueryHandler,
    },
    domain::{Input, JobOwner},
    infrastructure::Postgres,
};
use flare_admin_kernel::api::{Page, TenantId};
fn repo(s: &AppState) -> Postgres {
    crate::bootstrap::wire::kernel::job_repository(s.pool.clone())
}
fn commands(s: &AppState) -> CommandHandler<Postgres> {
    CommandHandler {
        repository: repo(s),
        registry: s.tasks.clone(),
    }
}
/// Authentication fixes scope; the route guard checks actual role permissions separately.
fn owner(a: &Actor) -> flare_admin_kernel::api::Result<JobOwner> {
    match a.tenant_id.as_deref() {
        Some(id) => TenantId::new(id).map(JobOwner::Tenant),
        None => Ok(JobOwner::Platform),
    }
}
pub async fn handlers(State(s): State<AppState>, Extension(a): Extension<Actor>) -> ApiResult {
    ok(s.tasks.descriptors_for(owner(&a)?.scope()))
}
pub async fn list(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Query(p): Query<Page>,
) -> ApiResult {
    ok(QueryHandler(repo(&s)).list(&owner(&a)?, p).await?)
}
pub async fn runs(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Query(p): Query<Page>,
) -> ApiResult {
    ok(QueryHandler(repo(&s)).runs(&owner(&a)?, &id, p).await?)
}
async fn save(s: AppState, a: Actor, id: Option<String>, b: Input) -> ApiResult {
    let t = owner(&a)?;
    let id = commands(&s)
        .save(SaveJob {
            owner: t.clone(),
            id,
            input: b,
        })
        .await?;
    ok(QueryHandler(repo(&s)).detail(&t, &id).await?)
}
pub async fn create(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Json(b): Json<Input>,
) -> ApiResult {
    save(s, a, None, b).await
}
pub async fn update(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
    Json(b): Json<Input>,
) -> ApiResult {
    save(s, a, Some(id), b).await
}
pub async fn delete(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    commands(&s).delete(&owner(&a)?, &id).await?;
    ok(serde_json::json!("ok"))
}
pub async fn trigger(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Path(id): Path<String>,
) -> ApiResult {
    commands(&s).trigger(&owner(&a)?, &id).await?;
    ok(serde_json::json!("已加入执行队列"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authenticated_scope_not_a_virtual_role_decides_job_ownership() {
        let mut a = Actor {
            id: "1".into(),
            name: "test".into(),
            tenant_id: None,
            role: "sre".into(),
            must_change_password: false,
        };
        assert_eq!(owner(&a).unwrap(), JobOwner::Platform);
        a.role = "custom".into();
        assert_eq!(owner(&a).unwrap(), JobOwner::Platform);
        a.tenant_id = Some("123".into());
        assert_eq!(
            owner(&a).unwrap(),
            JobOwner::Tenant(TenantId::new("123").unwrap())
        );
        a.role = "platform_admin".into();
        assert_eq!(owner(&a).unwrap().as_str(), "123");
        a.tenant_id = Some("*".into());
        assert!(owner(&a).is_err());
    }
}
