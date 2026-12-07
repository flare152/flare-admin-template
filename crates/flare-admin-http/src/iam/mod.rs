//! Staff-session and IAM HTTP handlers, and their route rows.
pub mod auth;
pub mod browser;
pub mod dto;
pub mod jit;
pub mod mail;
pub mod management;
pub mod mfa;
pub mod session;

use crate::{host::AdminHost, route::Route};

/// Every IAM row: [`session_routes`] then [`staff_routes`]. A host that publishes its own rows in
/// between (to keep a published route order) mounts the two halves itself; one that serves a row
/// differently filters it out and lists its own.
pub fn iam_routes<S: AdminHost>() -> Vec<Route<S>> {
    [session_routes(), staff_routes()].concat()
}

/// Sign-in, the staff member's own session, MFA, JIT, tokens and password mail, and JIT review.
pub fn session_routes<S: AdminHost>() -> Vec<Route<S>> {
    crate::routes! {
        POST "/api/v1/admin/auth/session" => crate::iam::session::session_login::<S>, Command, Anonymous, [];
        POST "/api/v1/admin/auth/session/refresh" => crate::iam::session::session_refresh::<S>, Command, Anonymous, [];
        POST "/api/v1/admin/auth/session/mfa" => crate::iam::mfa::complete_login::<S>, Command, Anonymous, [];
        GET "/api/v1/admin/me/mfa" => crate::iam::mfa::status::<S>, Query, Session, [];
        DELETE "/api/v1/admin/me/mfa" => crate::iam::mfa::disable::<S>, Command, Session, [];
        POST "/api/v1/admin/me/mfa/enrollment" => crate::iam::mfa::enroll::<S>, Command, Session, [];
        POST "/api/v1/admin/me/mfa/confirm" => crate::iam::mfa::confirm::<S>, Command, Session, [];
        POST "/api/v1/admin/me/mfa/verify" => crate::iam::mfa::verify::<S>, Command, Session, [];
        GET "/api/v1/admin/me/jit" => crate::iam::jit::mine::<S>, Query, Session, [];
        POST "/api/v1/admin/me/jit" => crate::iam::jit::request::<S>, Command, Session, [];
        DELETE "/api/v1/admin/me/jit/{id}" => crate::iam::jit::cancel::<S>, Command, Session, [];
        GET "/api/v1/admin/me/jit/options" => crate::iam::jit::options::<S>, Query, Session, [];
        POST "/api/v1/admin/auth/password/request" => crate::iam::mail::request::<S>, Command, Anonymous, [];
        POST "/api/v1/admin/auth/password/complete" => crate::iam::mail::complete::<S>, Command, Anonymous, [];
        POST "/api/v1/admin/rbac/employees/{id}/invitation" => crate::iam::mail::invite::<S>, Command, Permission("admin:rbac:employees:password"), [];
        GET "/api/v1/admin/rbac/jit" => crate::iam::jit::review::<S>, Query, Permission("admin:rbac:employees:assign_roles:manage"), [];
        POST "/api/v1/admin/rbac/jit/{id}/decision" => crate::iam::jit::decide::<S>, Command, Permission("admin:rbac:employees:assign_roles:manage"), [];
        GET "/api/v1/admin/me/tokens" => crate::iam::session::tokens_list::<S>, Query, Session, [];
        POST "/api/v1/admin/me/tokens" => crate::iam::session::tokens_create::<S>, Command, Session, [];
        DELETE "/api/v1/admin/me/tokens/{id}" => crate::iam::session::tokens_revoke::<S>, Command, Session, [];
        GET "/api/v1/admin/auth/options" => crate::iam::auth::options::<S>, Query, Anonymous, [];
        POST "/api/v1/admin/auth/logout" => crate::iam::auth::logout::<S>, Command, Session, [];
        GET "/api/v1/admin/me" => crate::iam::auth::me::<S>, Query, Session, [];
        PUT "/api/v1/admin/me" => crate::iam::auth::update_me::<S>, Command, Session, [];
        PUT "/api/v1/admin/me/preferences" => crate::iam::auth::update_preferences::<S>, Command, Session, [];
    }
}

/// Staff, roles, role bindings and the permission catalog.
pub fn staff_routes<S: AdminHost>() -> Vec<Route<S>> {
    crate::routes! {
        GET "/api/v1/admin/me/permissions" => crate::iam::management::my_permissions::<S>, Query, Session, [];
        GET "/api/v1/admin/permission-catalog" => crate::iam::management::permission_catalog::<S>, Query, Permission("admin:rbac:roles"), [];
        GET "/api/v1/admin/rbac/employees" => crate::iam::management::employees::<S>, Query, Permission("admin:rbac:employees"), [];
        POST "/api/v1/admin/rbac/employees" => crate::iam::management::create_employee::<S>, Command, Permission("admin:rbac:employees:create"), [];
        GET "/api/v1/admin/rbac/employees/{id}" => crate::iam::management::employee::<S>, Query, Permission("admin:rbac:employees"), [];
        PUT "/api/v1/admin/rbac/employees/{id}" => crate::iam::management::update_employee::<S>, Command, Permission("admin:rbac:employees:update"), [];
        DELETE "/api/v1/admin/rbac/employees/{id}" => crate::iam::management::delete_employee::<S>, Command, Permission("admin:rbac:employees:delete"), [AuditReasonRequired];
        POST "/api/v1/admin/rbac/employees/{id}/password" => crate::iam::management::reset_password::<S>, Command, Permission("admin:rbac:employees:password"), [];
        POST "/api/v1/admin/rbac/employees/{id}/mfa/reset" => crate::iam::management::reset_mfa::<S>, Command, Permission("admin:rbac:employees:password"), [AuditReasonRequired];
        GET "/api/v1/admin/rbac/employees/{id}/roles" => crate::iam::management::bindings::<S>, Query, Permission("admin:rbac:employees:assign_roles"), [];
        POST "/api/v1/admin/rbac/employees/{id}/roles" => crate::iam::management::grant_binding::<S>, Command, Permission("admin:rbac:employees:assign_roles:manage"), [];
        DELETE "/api/v1/admin/rbac/employees/{id}/roles" => crate::iam::management::revoke_binding::<S>, Command, Permission("admin:rbac:employees:assign_roles:manage"), [];
        GET "/api/v1/admin/rbac/employees/{id}/permissions" => crate::iam::management::subject_permissions::<S>, Query, Permission("admin:rbac:employees:assign_roles"), [];
        GET "/api/v1/admin/rbac/roles" => crate::iam::management::roles::<S>, Query, Permission("admin:rbac:roles"), [];
        POST "/api/v1/admin/rbac/roles" => crate::iam::management::create_role::<S>, Command, Permission("admin:rbac:roles:create"), [];
        GET "/api/v1/admin/rbac/roles/{id}" => crate::iam::management::role::<S>, Query, Permission("admin:rbac:roles"), [];
        PUT "/api/v1/admin/rbac/roles/{id}" => crate::iam::management::update_role::<S>, Command, Permission("admin:rbac:roles:update"), [];
        DELETE "/api/v1/admin/rbac/roles/{id}" => crate::iam::management::delete_role::<S>, Command, Permission("admin:rbac:roles:delete"), [AuditReasonRequired];
        GET "/api/v1/admin/rbac/roles/{id}/permissions" => crate::iam::management::role_permissions::<S>, Query, Permission("admin:rbac:roles:assign"), [];
        PUT "/api/v1/admin/rbac/roles/{id}/permissions" => crate::iam::management::set_permissions::<S>, Command, Permission("admin:rbac:roles:assign"), [];
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::FakeHost;

    fn rows(routes: Vec<crate::Route<FakeHost>>) -> Vec<String> {
        routes
            .iter()
            .map(|r| {
                format!(
                    "{} {} {:?} {:?} {:?}",
                    r.method, r.path, r.kind, r.access, r.flags
                )
            })
            .collect()
    }

    #[test]
    fn iam_routes_are_session_routes_then_staff_routes() {
        let iam = rows(super::iam_routes());
        let mut halves = rows(super::session_routes());
        halves.extend(rows(super::staff_routes()));
        assert_eq!(iam, halves);
        assert_eq!(iam.len(), 45);
        assert!(iam[0].starts_with("POST /api/v1/admin/auth/session "));
        assert!(iam[24].starts_with("PUT /api/v1/admin/me/preferences "));
        assert!(iam[25].starts_with("GET /api/v1/admin/me/permissions "));
    }
}
