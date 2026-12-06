//! The platform contexts' route table (layout §3 C3, C8): one row per Management route, read by
//! the router, the guard's permission decision and the `contracts/admin` route catalog through
//! the host's table. The host places [`platform_routes`] and [`catalog_routes`] in its table.
use crate::PlatformHost;
use flare_admin_http::{Route, routes};

/// Announcements, settings and login domains, jobs and audit.
pub fn platform_routes<S: PlatformHost>() -> Vec<Route<S>> {
    routes! {
        GET "/api/v1/admin/me/notices" => crate::notices::mine::<S>, Query, Session, [];
        GET "/api/v1/admin/system/settings" => crate::settings::get::<S>, Query, Permission("admin:settings"), [];
        PUT "/api/v1/admin/system/settings" => crate::settings::save::<S>, Command, Permission("admin:settings:update"), [];
        GET "/api/v1/admin/system/domains" => crate::settings::domains::<S>, Query, Permission("admin:rbac:tenants:domains"), [];
        PUT "/api/v1/admin/system/domains" => crate::settings::save_domains::<S>, Command, Permission("admin:rbac:tenants:domains"), [];
        GET "/api/v1/admin/system/jobs" => crate::jobs::list::<S>, Query, Permission("admin:jobs"), [];
        POST "/api/v1/admin/system/jobs" => crate::jobs::create::<S>, Command, Permission("admin:jobs:create"), [];
        PUT "/api/v1/admin/system/jobs/{id}" => crate::jobs::update::<S>, Command, Permission("admin:jobs:update"), [];
        DELETE "/api/v1/admin/system/jobs/{id}" => crate::jobs::delete::<S>, Command, Permission("admin:jobs:delete"), [];
        POST "/api/v1/admin/system/jobs/{id}/run" => crate::jobs::trigger::<S>, Command, Permission("admin:jobs:run"), [];
        GET "/api/v1/admin/system/jobs/{id}/runs" => crate::jobs::runs::<S>, Query, Permission("admin:jobs"), [];
        GET "/api/v1/admin/system/job-handlers" => crate::jobs::handlers::<S>, Query, Permission("admin:jobs"), [];
        GET "/api/v1/admin/system/operation-logs" => crate::audit::list::<S>, Query, Permission("admin:logs"), [];
        GET "/api/v1/admin/audit/requests" => crate::audit::requests::<S>, Query, Permission("admin:logs"), [];
        GET "/api/v1/admin/audit/health" => crate::audit::health::<S>, Query, Permission("admin:logs"), [];
        GET "/api/v1/admin/notices" => crate::notices::list::<S>, Query, Permission("admin:notices"), [];
        POST "/api/v1/admin/notices" => crate::notices::create::<S>, Command, Permission("admin:notices:write"), [];
        GET "/api/v1/admin/notices/{id}" => crate::notices::get::<S>, Query, Permission("admin:notices"), [];
        PUT "/api/v1/admin/notices/{id}" => crate::notices::update::<S>, Command, Permission("admin:notices:write"), [];
        DELETE "/api/v1/admin/notices/{id}" => crate::notices::delete::<S>, Command, Permission("admin:notices:write"), [AuditReasonRequired];
    }
}

/// Tenants, dictionaries and files.
pub fn catalog_routes<S: PlatformHost>() -> Vec<Route<S>> {
    routes! {
        GET "/api/v1/admin/tenants" => crate::tenancy::tenants::<S>, Query, Permission("catalog:tenants:read"), [];
        POST "/api/v1/admin/tenants" => crate::tenancy::create_tenant::<S>, Command, Permission("catalog:tenants:create"), [];
        GET "/api/v1/admin/tenants/{tenant}" => crate::tenancy::tenant::<S>, Query, Permission("catalog:tenants:read"), [];
        PUT "/api/v1/admin/tenants/{tenant}" => crate::tenancy::update_tenant::<S>, Command, Permission("catalog:tenants:update"), [];
        GET "/api/v1/admin/system/dictionary-categories" => crate::dictionary::categories::<S>, Query, Permission("admin:dictionaries"), [];
        POST "/api/v1/admin/system/dictionary-categories" => crate::dictionary::create_category::<S>, Command, Permission("admin:dictionaries:create"), [];
        PUT "/api/v1/admin/system/dictionary-categories/{id}" => crate::dictionary::update_category::<S>, Command, Permission("admin:dictionaries:update"), [];
        DELETE "/api/v1/admin/system/dictionary-categories/{id}" => crate::dictionary::delete_category::<S>, Command, Permission("admin:dictionaries:delete"), [];
        GET "/api/v1/admin/system/dictionary-options/{code}" => crate::dictionary::options::<S>, Query, Session, [];
        GET "/api/v1/admin/system/dictionaries" => crate::dictionary::list::<S>, Query, Permission("admin:dictionaries"), [];
        POST "/api/v1/admin/system/dictionaries" => crate::dictionary::create::<S>, Command, Permission("admin:dictionaries:create"), [];
        GET "/api/v1/admin/system/dictionaries/{id}" => crate::dictionary::detail::<S>, Query, Permission("admin:dictionaries"), [];
        PUT "/api/v1/admin/system/dictionaries/{id}" => crate::dictionary::update::<S>, Command, Permission("admin:dictionaries:update"), [];
        DELETE "/api/v1/admin/system/dictionaries/{id}" => crate::dictionary::delete::<S>, Command, Permission("admin:dictionaries:delete"), [];
        GET "/api/v1/admin/system/dictionaries/by-code/{code}" => crate::dictionary::by_code::<S>, Query, Permission("admin:dictionaries"), [];
        GET "/api/v1/admin/system/files" => crate::files::list::<S>, Query, Permission("admin:files"), [];
        POST "/api/v1/admin/system/files" => crate::files::upload::<S>, Command, Permission("admin:files:upload"), [BodyLimit(11 * 1024 * 1024)];
        PUT "/api/v1/admin/system/files/{id}" => crate::files::rename::<S>, Command, Permission("admin:files:update"), [];
        DELETE "/api/v1/admin/system/files/{id}" => crate::files::delete::<S>, Command, Permission("admin:files:delete"), [];
        GET "/api/v1/admin/system/files/{id}/download" => crate::files::download::<S>, Query, Permission("admin:files:download"), [];
    }
}
