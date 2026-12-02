use crate::{
    AppState, auth,
    error::{ApiError, ApiResult, ok},
    guard::Actor,
};
use axum::{
    Json,
    extract::{Extension, Query, State},
};
use flare_admin_settings::{
    application::commands::CommandHandler,
    domain::{DomainBinding, Overrides},
    infrastructure::Postgres,
};
use serde_json::json;
#[derive(serde::Deserialize)]
pub struct Scope {
    tenant_id: Option<String>,
}
fn scope(a: &Actor, q: Scope) -> Result<Option<String>, ApiError> {
    if let Some(t) = &a.tenant_id {
        if q.tenant_id.as_ref().is_some_and(|v| v != t) {
            return Err(ApiError::forbidden());
        }
        Ok(Some(t.clone()))
    } else {
        if let Some(t) = &q.tenant_id {
            flare_admin_kernel::TenantId::new(t)?;
        }
        Ok(q.tenant_id)
    }
}
pub async fn get(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Query(q): Query<Scope>,
) -> ApiResult {
    let scope = scope(&a, q)?;
    ok(
        json!({"mode":s.deployment.mode,"scope":scope,"snapshot":auth::settings(&s).get(scope.as_deref()).await?}),
    )
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    overrides: Overrides,
    revision: i64,
}
pub async fn save(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Query(q): Query<Scope>,
    Json(b): Json<Save>,
) -> ApiResult {
    let scope = scope(&a, q)?;
    CommandHandler(Postgres {
        pool: s.pool.clone(),
    })
    .save(scope.clone(), b.overrides, b.revision)
    .await?;
    get(State(s), Extension(a), Query(Scope { tenant_id: scope })).await
}
pub async fn domains(State(s): State<AppState>, Extension(a): Extension<Actor>) -> ApiResult {
    if a.tenant_id.is_some() || s.deployment.mode == flare_admin_settings::domain::AppMode::Single {
        return Err(ApiError::forbidden());
    }
    ok(json!(auth::settings(&s).domains().await?))
}
pub async fn save_domains(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Json(b): Json<Vec<DomainBinding>>,
) -> ApiResult {
    if a.tenant_id.is_some() {
        return Err(ApiError::forbidden());
    }
    CommandHandler(Postgres {
        pool: s.pool.clone(),
    })
    .replace_domains(b, &s.deployment)
    .await?;
    domains(State(s), Extension(a)).await
}
