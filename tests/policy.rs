use axum::http::Method;
use iam_rbac_axum::{MatchedRoutePermission, http_route_path_matches, match_required_permission};
use iam_rbac_core::dto::HttpRoutePolicy;
fn policy(path: &str, code: &str, bypass: bool, priority: i32) -> HttpRoutePolicy {
    HttpRoutePolicy {
        method: "GET".into(),
        path_pattern: path.into(),
        permission_id: None,
        permission_code: Some(code.into()),
        obj: String::new(),
        act: String::new(),
        bypass,
        priority,
    }
}
#[test]
fn broad_bypass_does_not_override_specific_policy() {
    let p = vec![
        policy("/api/*", "", true, 1),
        policy("/api/private", "private:read", false, 100),
    ];
    assert!(
        matches!(match_required_permission(&Method::GET,"/api/private",&p),Some(Ok(MatchedRoutePermission::PermissionCode(c))) if c=="private:read")
    );
}
#[test]
fn path_placeholders_do_not_match_multiple_segments() {
    assert!(http_route_path_matches("/jobs/123/runs", "/jobs/*/runs"));
    assert!(!http_route_path_matches(
        "/jobs/123/other/runs",
        "/jobs/*/runs"
    ));
}
#[test]
fn tokens_are_unique_and_require_tenant() {
    let jwt = iam_core::Hs256AccessJwt::new("test-secret-at-least-thirty-two-bytes-long", 3600);
    assert!(jwt.issue("1", "admin", None).is_err());
    assert_ne!(
        jwt.issue("1", "admin", Some("2")).unwrap(),
        jwt.issue("1", "admin", Some("2")).unwrap()
    );
}
