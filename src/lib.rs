pub mod auth;
pub mod config;
pub mod error;
pub mod guard;
pub mod localization;
pub mod modules;
pub mod scheduler;

use axum::{
    Router, middleware,
    routing::{get, post},
};
use flare_admin_iam::infrastructure::rbac::SqlxIamRepository;
use flare_admin_iam::{application::IamService, domain::cache::NoOpPermissionCache};
use flare_admin_kernel::Hs256AccessJwt;
use sqlx::PgPool;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub deployment: flare_admin_settings::domain::Deployment,
    pub captcha: flare_admin_iam::infrastructure::captcha::Captcha,
    pub tasks: flare_admin_scheduler::application::Registry,
    pub jwt: Arc<Hs256AccessJwt>,
}
impl AppState {
    pub fn iam(&self) -> IamService<SqlxIamRepository<NoOpPermissionCache>> {
        IamService::new(SqlxIamRepository::new(
            self.pool.clone(),
            Arc::new(NoOpPermissionCache),
        ))
    }
}
pub fn router(state: AppState) -> Router {
    let options = crate::modules::iam::RbacApiOptions::new(
        Arc::new(|s: &AppState| s.iam()),
        flare_admin_http::hs256_caller_extractor(state.jwt.clone()),
    );
    let admin = Router::new()
        .route("/api/v1/admin/rbac/auth/login", post(auth::login))
        .route("/api/v1/admin/auth/options", get(auth::options))
        .route("/api/v1/admin/auth/captcha", post(auth::captcha))
        .route("/api/v1/admin/rbac/auth/refresh", post(auth::refresh))
        .route("/api/v1/admin/auth/logout", post(auth::logout))
        .route("/api/v1/admin/me", get(auth::me).put(auth::update_me))
        .merge(modules::router());
    crate::modules::iam::register_rbac_routes(admin, options)
        .route_layer(middleware::from_fn_with_state(state.clone(), guard::access))
        .route(
            "/health",
            get(|| async { axum::Json(serde_json::json!({"status":"ok"})) }),
        )
        .route(
            "/ready",
            get(
                |axum::extract::State(s): axum::extract::State<AppState>| async move {
                    sqlx::query("SELECT 1")
                        .execute(&s.pool)
                        .await
                        .map(|_| "ready")
                        .map_err(|_| axum::http::StatusCode::SERVICE_UNAVAILABLE)
                },
            ),
        )
        .layer(axum::extract::DefaultBodyLimit::max(1024 * 1024))
        .layer(middleware::from_fn(localization::response_language))
        .with_state(state)
}

pub mod infrastructure;
