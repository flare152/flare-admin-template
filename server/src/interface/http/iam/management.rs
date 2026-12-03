//! Normal employee/role/binding HTTP entry. All writes use the target IAM owning UOW.
use crate::{
    AppState,
    error::{ApiError, ApiResult, ok},
    interface::http::guard::access,
    interface::http::guard::audit_reason::AuditReason,
};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
    http::HeaderMap,
};
use flare_admin_iam::api::BindingScope;
use flare_admin_iam::api::{Actor, StaffManagementCommandHandler, StaffManagementQueryHandler, *};
use flare_admin_iam::api::{ChangePasswordCommand, SavePermissionCommand};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScopeQuery {
    tenant_id: Option<String>,
    keyword: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}
async fn context(
    s: &AppState,
    h: &HeaderMap,
    q: &ScopeQuery,
) -> Result<(StaffManagementCommandHandler, Actor, BindingScope), ApiError> {
    context_for_actor(s, access::authenticate(s, h).await?.actor, q)
}
fn context_for_actor(
    s: &AppState,
    actor: Actor,
    q: &ScopeQuery,
) -> Result<(StaffManagementCommandHandler, Actor, BindingScope), ApiError> {
    let scope = target_scope(&actor, q)?;
    Ok((
        StaffManagementCommandHandler::new(
            s.pool.clone(),
            s.staff_keys.projection_keys.clone(),
            Arc::new(flare_admin_iam::api::RoleChangeOutbox),
            s.iam.clone(),
        ),
        actor,
        scope,
    ))
}

async fn query_context(
    s: &AppState,
    h: &HeaderMap,
    q: &ScopeQuery,
) -> Result<(StaffManagementQueryHandler, Actor, BindingScope), ApiError> {
    let actor = access::authenticate(s, h).await?.actor;
    let scope = target_scope(&actor, q)?;
    Ok((
        StaffManagementQueryHandler::new(s.pool.clone(), s.iam.clone()),
        actor,
        scope,
    ))
}

fn target_scope(actor: &Actor, q: &ScopeQuery) -> Result<BindingScope, ApiError> {
    let tenant = q.tenant_id.as_deref().or(actor.tenant_id.as_deref());
    if actor.tenant_id.is_some() && tenant != actor.tenant_id.as_deref() {
        return Err(ApiError::forbidden());
    }
    Ok(tenant
        .map(BindingScope::tenant)
        .transpose()
        .map_err(|_| ApiError::bad("invalid tenant"))?
        .unwrap_or(BindingScope::Platform))
}
pub(crate) async fn my_permissions(State(s): State<AppState>, h: HeaderMap) -> ApiResult {
    let actor = access::authenticate(&s, &h).await?.actor;
    ok(
        crate::interface::http::iam::session::permissions(&s, &actor)
            .await?
            .into(),
    )
}
pub(crate) async fn permission_catalog(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
) -> ApiResult {
    let (store, actor, scope) = query_context(&s, &h, &q).await?;
    ok(store.permission_catalog(&actor, &scope).await?)
}
pub(crate) async fn employees(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
) -> ApiResult {
    let (store, actor, scope) = query_context(&s, &h, &q).await?;
    ok(store
        .employees(
            &actor,
            &scope,
            q.keyword.as_deref().unwrap_or(""),
            q.limit.unwrap_or(100),
            q.offset.unwrap_or(0),
        )
        .await?)
}
pub(crate) async fn employee(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
) -> ApiResult {
    let (store, actor, scope) = query_context(&s, &h, &q).await?;
    ok(store.employee(&actor, &scope, &id).await?)
}
pub(crate) async fn create_employee(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Json(input): Json<CreateEmployee>,
) -> ApiResult {
    let (store, actor, scope) = context(&s, &h, &q).await?;
    ok(store.create_employee(&actor, &scope, input).await?)
}
pub(crate) async fn update_employee(
    State(s): State<AppState>,
    h: HeaderMap,
    Extension(reason): Extension<AuditReason>,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
    Json(input): Json<UpdateEmployee>,
) -> ApiResult {
    let (store, actor, scope) = context(&s, &h, &q).await?;
    // The locked employee state determines whether this update disables an active account.
    let reason_stated = reason.text().is_some();
    ok(store
        .update_employee(&actor, &scope, &id, input, reason_stated)
        .await?)
}
pub(crate) async fn delete_employee(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
) -> ApiResult {
    let (store, actor, scope) = context(&s, &h, &q).await?;
    store.delete_employee(&actor, &scope, &id).await?;
    ok(Value::Null)
}
pub(crate) async fn reset_password(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
    Json(input): Json<crate::interface::http::iam::dto::PasswordInput>,
) -> ApiResult {
    let input: ChangePasswordCommand = input.into();
    let (store, actor, scope) = context(&s, &h, &q).await?;
    store
        .reset_password(&actor, &scope, &id, &input.password)
        .await?;
    ok(Value::Null)
}
pub(crate) async fn reset_mfa(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
) -> ApiResult {
    let authenticated = access::authenticate(&s, &h).await?;
    let sid = crate::interface::http::iam::session::interactive_sid(&authenticated.credential)?;
    let (store, actor, scope) = context_for_actor(&s, authenticated.actor, &q)?;
    let changed = store.reset_mfa(&actor, &scope, &sid, &id).await?;
    ok(json!({"changed": changed}))
}
pub(crate) async fn bindings(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
) -> ApiResult {
    let (store, actor, scope) = query_context(&s, &h, &q).await?;
    ok(store.bindings(&actor, &scope, &id).await?)
}
pub(crate) async fn grant_binding(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
    Json(input): Json<crate::interface::http::iam::dto::BindingInput>,
) -> ApiResult {
    let input: NewBinding = input.into();
    let (store, actor, scope) = context(&s, &h, &q).await?;
    ok(json!({"changed":store.change_binding(&actor,&scope,&id,input,false).await?}))
}
pub(crate) async fn revoke_binding(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
    Json(input): Json<crate::interface::http::iam::dto::BindingInput>,
) -> ApiResult {
    let input: NewBinding = input.into();
    let (store, actor, scope) = context(&s, &h, &q).await?;
    ok(json!({"changed":store.change_binding(&actor,&scope,&id,input,true).await?}))
}
pub(crate) async fn subject_permissions(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
) -> ApiResult {
    let (store, actor, scope) = query_context(&s, &h, &q).await?;
    ok(store.subject_permissions(&actor, &scope, &id).await?)
}
pub(crate) async fn roles(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
) -> ApiResult {
    let (store, actor, scope) = query_context(&s, &h, &q).await?;
    ok(store.roles(&actor, &scope, None).await?)
}
pub(crate) async fn role(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
) -> ApiResult {
    let (store, actor, scope) = query_context(&s, &h, &q).await?;
    ok(store.roles(&actor, &scope, Some(&id)).await?)
}
pub(crate) async fn create_role(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Json(input): Json<crate::interface::http::iam::dto::RoleInput>,
) -> ApiResult {
    let input: RoleDefinition = input.into();
    let (store, actor, scope) = context(&s, &h, &q).await?;
    ok(store.save_role(&actor, &scope, None, input).await?)
}
pub(crate) async fn update_role(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
    Json(input): Json<crate::interface::http::iam::dto::RoleInput>,
) -> ApiResult {
    let input: RoleDefinition = input.into();
    let (store, actor, scope) = context(&s, &h, &q).await?;
    ok(store.save_role(&actor, &scope, Some(&id), input).await?)
}
pub(crate) async fn delete_role(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
) -> ApiResult {
    let (store, actor, scope) = context(&s, &h, &q).await?;
    store.delete_role(&actor, &scope, &id).await?;
    ok(Value::Null)
}
pub(crate) async fn role_permissions(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
) -> ApiResult {
    let (store, actor, scope) = query_context(&s, &h, &q).await?;
    let role = store.roles(&actor, &scope, Some(&id)).await?;
    ok(role["permission_codes"].clone())
}
pub(crate) async fn set_permissions(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ScopeQuery>,
    Path(id): Path<String>,
    Json(input): Json<crate::interface::http::iam::dto::PermissionInput>,
) -> ApiResult {
    let input: SavePermissionCommand = input.into();
    let (store, actor, scope) = context(&s, &h, &q).await?;
    store
        .set_permissions(&actor, &scope, &id, input.permission_codes)
        .await?;
    ok(Value::Null)
}
