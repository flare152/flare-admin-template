//! The template's route table (layout §3 C3, C8): the IAM rows of `flare-admin-http` and the
//! template's own rows, in the order the published route catalog lists them. The router, the
//! guard's permission decision and the `contracts/admin` route catalog all read [`routes`].
use crate::AppState;
use flare_admin_http::{Route, routes, session_routes, staff_routes};

pub fn routes() -> Vec<Route<AppState>> {
    [session_routes(), own(), staff_routes(), catalog()].concat()
}

fn own() -> Vec<Route<AppState>> {
    routes! {
        GET "/api/v1/admin/me/notices" => crate::interface::http::notices::mine, Query, Session, [];
        GET "/api/v1/admin/system/settings" => crate::interface::http::settings::get, Query, Permission("admin:settings"), [];
        PUT "/api/v1/admin/system/settings" => crate::interface::http::settings::save, Command, Permission("admin:settings:update"), [];
        GET "/api/v1/admin/system/domains" => crate::interface::http::settings::domains, Query, Permission("admin:rbac:tenants:domains"), [];
        PUT "/api/v1/admin/system/domains" => crate::interface::http::settings::save_domains, Command, Permission("admin:rbac:tenants:domains"), [];
        GET "/api/v1/admin/system/jobs" => crate::interface::http::jobs::list, Query, Permission("admin:jobs"), [];
        POST "/api/v1/admin/system/jobs" => crate::interface::http::jobs::create, Command, Permission("admin:jobs:create"), [];
        PUT "/api/v1/admin/system/jobs/{id}" => crate::interface::http::jobs::update, Command, Permission("admin:jobs:update"), [];
        DELETE "/api/v1/admin/system/jobs/{id}" => crate::interface::http::jobs::delete, Command, Permission("admin:jobs:delete"), [];
        POST "/api/v1/admin/system/jobs/{id}/run" => crate::interface::http::jobs::trigger, Command, Permission("admin:jobs:run"), [];
        GET "/api/v1/admin/system/jobs/{id}/runs" => crate::interface::http::jobs::runs, Query, Permission("admin:jobs"), [];
        GET "/api/v1/admin/system/job-handlers" => crate::interface::http::jobs::handlers, Query, Permission("admin:jobs"), [];
        GET "/api/v1/admin/system/operation-logs" => crate::interface::http::audit::list, Query, Permission("admin:logs"), [];
        GET "/api/v1/admin/audit/requests" => crate::interface::http::audit::requests, Query, Permission("admin:logs"), [];
        GET "/api/v1/admin/audit/health" => crate::interface::http::audit::health, Query, Permission("admin:logs"), [];
        GET "/api/v1/admin/notices" => crate::interface::http::notices::list, Query, Permission("admin:notices"), [];
        POST "/api/v1/admin/notices" => crate::interface::http::notices::create, Command, Permission("admin:notices:write"), [];
        GET "/api/v1/admin/notices/{id}" => crate::interface::http::notices::get, Query, Permission("admin:notices"), [];
        PUT "/api/v1/admin/notices/{id}" => crate::interface::http::notices::update, Command, Permission("admin:notices:write"), [];
        DELETE "/api/v1/admin/notices/{id}" => crate::interface::http::notices::delete, Command, Permission("admin:notices:write"), [AuditReasonRequired];
    }
}

fn catalog() -> Vec<Route<AppState>> {
    routes! {
        GET "/api/v1/admin/tenants" => crate::interface::http::tenancy::tenants, Query, Permission("catalog:tenants:read"), [];
        POST "/api/v1/admin/tenants" => crate::interface::http::tenancy::create_tenant, Command, Permission("catalog:tenants:create"), [];
        GET "/api/v1/admin/tenants/{tenant}" => crate::interface::http::tenancy::tenant, Query, Permission("catalog:tenants:read"), [];
        PUT "/api/v1/admin/tenants/{tenant}" => crate::interface::http::tenancy::update_tenant, Command, Permission("catalog:tenants:update"), [];
        GET "/api/v1/admin/system/dictionary-categories" => crate::interface::http::dictionary::categories, Query, Permission("admin:dictionaries"), [];
        POST "/api/v1/admin/system/dictionary-categories" => crate::interface::http::dictionary::create_category, Command, Permission("admin:dictionaries:create"), [];
        PUT "/api/v1/admin/system/dictionary-categories/{id}" => crate::interface::http::dictionary::update_category, Command, Permission("admin:dictionaries:update"), [];
        DELETE "/api/v1/admin/system/dictionary-categories/{id}" => crate::interface::http::dictionary::delete_category, Command, Permission("admin:dictionaries:delete"), [];
        GET "/api/v1/admin/system/dictionary-options/{code}" => crate::interface::http::dictionary::options, Query, Session, [];
        GET "/api/v1/admin/system/dictionaries" => crate::interface::http::dictionary::list, Query, Permission("admin:dictionaries"), [];
        POST "/api/v1/admin/system/dictionaries" => crate::interface::http::dictionary::create, Command, Permission("admin:dictionaries:create"), [];
        GET "/api/v1/admin/system/dictionaries/{id}" => crate::interface::http::dictionary::detail, Query, Permission("admin:dictionaries"), [];
        PUT "/api/v1/admin/system/dictionaries/{id}" => crate::interface::http::dictionary::update, Command, Permission("admin:dictionaries:update"), [];
        DELETE "/api/v1/admin/system/dictionaries/{id}" => crate::interface::http::dictionary::delete, Command, Permission("admin:dictionaries:delete"), [];
        GET "/api/v1/admin/system/dictionaries/by-code/{code}" => crate::interface::http::dictionary::by_code, Query, Permission("admin:dictionaries"), [];
        GET "/api/v1/admin/system/files" => crate::interface::http::files::list, Query, Permission("admin:files"), [];
        POST "/api/v1/admin/system/files" => crate::interface::http::files::upload, Command, Permission("admin:files:upload"), [BodyLimit(11 * 1024 * 1024)];
        PUT "/api/v1/admin/system/files/{id}" => crate::interface::http::files::rename, Command, Permission("admin:files:update"), [];
        DELETE "/api/v1/admin/system/files/{id}" => crate::interface::http::files::delete, Command, Permission("admin:files:delete"), [];
        GET "/api/v1/admin/system/files/{id}/download" => crate::interface::http::files::download, Query, Permission("admin:files:download"), [];
        GET "/api/v1/admin/system/assets" => crate::interface::http::asset::list, Query, Permission("admin:assets"), [];
        POST "/api/v1/admin/system/assets" => crate::interface::http::asset::create, Command, Permission("admin:assets:create"), [];
        GET "/api/v1/admin/system/assets/{id}" => crate::interface::http::asset::detail, Query, Permission("admin:assets"), [];
        PUT "/api/v1/admin/system/assets/{id}" => crate::interface::http::asset::update, Command, Permission("admin:assets:update"), [];
        DELETE "/api/v1/admin/system/assets/{id}" => crate::interface::http::asset::delete, Command, Permission("admin:assets:delete"), [];
    }
}
