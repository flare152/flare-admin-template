pub mod asset;
pub mod dictionary;
pub mod files;
pub mod iam;
pub mod jobs;
pub mod logs;
pub mod settings;
use crate::AppState;
use axum::{
    Router,
    routing::{get, post},
};
pub fn router() -> Router<AppState> {
    Router::new()
        .merge(asset::router())
        .route(
            "/api/v1/admin/system/dictionary-categories",
            get(dictionary::categories).post(dictionary::create_category),
        )
        .route(
            "/api/v1/admin/system/dictionary-categories/{id}",
            axum::routing::put(dictionary::update_category).delete(dictionary::delete_category),
        )
        .route(
            "/api/v1/admin/system/dictionary-options/{code}",
            get(dictionary::options),
        )
        .route(
            "/api/v1/admin/system/settings",
            get(settings::get).put(settings::save),
        )
        .route(
            "/api/v1/admin/system/domains",
            get(settings::domains).put(settings::save_domains),
        )
        .route(
            "/api/v1/admin/system/files",
            get(files::list)
                .post(files::upload)
                .layer(axum::extract::DefaultBodyLimit::max(11 * 1024 * 1024)),
        )
        .route(
            "/api/v1/admin/system/files/{id}",
            axum::routing::put(files::rename).delete(files::delete),
        )
        .route(
            "/api/v1/admin/system/files/{id}/download",
            get(files::download),
        )
        .route("/api/v1/admin/system/overview", get(logs::overview))
        .route(
            "/api/v1/admin/system/dictionaries",
            get(dictionary::list).post(dictionary::create),
        )
        .route(
            "/api/v1/admin/system/dictionaries/{id}",
            get(dictionary::detail)
                .put(dictionary::update)
                .delete(dictionary::delete),
        )
        .route(
            "/api/v1/admin/system/dictionaries/by-code/{code}",
            get(dictionary::by_code),
        )
        .route(
            "/api/v1/admin/system/jobs",
            get(jobs::list).post(jobs::create),
        )
        .route(
            "/api/v1/admin/system/jobs/{id}",
            axum::routing::put(jobs::update).delete(jobs::delete),
        )
        .route("/api/v1/admin/system/jobs/{id}/run", post(jobs::trigger))
        .route("/api/v1/admin/system/jobs/{id}/runs", get(jobs::runs))
        .route("/api/v1/admin/system/job-handlers", get(jobs::handlers))
        .route("/api/v1/admin/system/operation-logs", get(logs::list))
}
