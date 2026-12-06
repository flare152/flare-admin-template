//! The host's route table (layout §3 C3, C8): the IAM rows of `flare-admin-http`, the platform
//! rows of `flare-admin-web` and each business module's rows, in the order the published route
//! catalog lists them. The router, the guard's permission decision and the `contracts/admin`
//! route catalog all read [`routes`]. Handlers live with their tables, not in the server.
use crate::AppState;
use flare_admin_http::{Route, session_routes, staff_routes};
use flare_admin_web::{catalog_routes, platform_routes};

pub fn routes() -> Vec<Route<AppState>> {
    [
        session_routes(),
        platform_routes(),
        staff_routes(),
        catalog_routes(),
        // Business modules (modules/); flare-codegen appends each generated module here.
        flare_admin_asset::api::routes(),
    ]
    .concat()
}
