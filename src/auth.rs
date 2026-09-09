use crate::{
    AppState,
    error::{ApiError, ApiResult, ok},
    guard::Actor,
};
use axum::{
    Json,
    extract::{Extension, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use flare_identity::{
    application::{commands::CommandHandler, queries::QueryHandler},
    domain::{Login, Profile},
    infrastructure::{Jwt, Postgres},
};
use serde_json::json;
pub fn bearer(h: &HeaderMap) -> Result<String, ApiError> {
    iam_rbac_axum::bearer_token_from_headers(h).map_err(|_| ApiError::unauthorized())
}
fn commands(s: &AppState) -> CommandHandler<Postgres, Postgres, Jwt> {
    CommandHandler {
        repository: Postgres {
            pool: s.pool.clone(),
        },
        read: Postgres {
            pool: s.pool.clone(),
        },
        tokens: Jwt(s.jwt.clone()),
    }
}
pub fn queries(s: &AppState) -> QueryHandler<Postgres, Jwt> {
    QueryHandler {
        read: Postgres {
            pool: s.pool.clone(),
        },
        tokens: Jwt(s.jwt.clone()),
    }
}
pub async fn login(State(s): State<AppState>, Json(b): Json<Login>) -> Result<Response, ApiError> {
    let result = commands(&s).login(b).await?;
    let mut response =
        ok(json!({"access_token":result.token,"token_type":"Bearer","expires_in":3600}))?
            .into_response();
    response.extensions_mut().insert(result.actor);
    Ok(response)
}
pub async fn refresh(State(s): State<AppState>, headers: HeaderMap) -> ApiResult {
    let token = commands(&s).refresh(&bearer(&headers)?).await?;
    ok(json!({"access_token":token,"token_type":"Bearer","expires_in":3600}))
}
pub async fn logout(State(s): State<AppState>, headers: HeaderMap) -> ApiResult {
    commands(&s).logout(&bearer(&headers)?).await?;
    ok(json!("ok"))
}
pub async fn me(State(s): State<AppState>, Extension(a): Extension<Actor>) -> ApiResult {
    ok(queries(&s).profile(&a).await?)
}
pub async fn update_me(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Json(b): Json<Profile>,
) -> ApiResult {
    commands(&s).update_profile(&a, b).await?;
    me(State(s), Extension(a)).await
}
