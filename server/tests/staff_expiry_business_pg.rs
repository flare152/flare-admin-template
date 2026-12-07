//! Focused business regression on one disposable local PostgreSQL database.
//! Uses real IAM adapters and the normal Platform HTTP router; Core transport is mocked.
//! Not migration/compatibility validation, deployment, or a full-stack/socket-close test.
#[path = "support/initial_schema_fixture.rs"]
mod initial_schema_fixture;

use flare_admin_iam::api::fingerprint;
use flare_admin_iam::api::{
    BoundStaffSessions, IdentityReadModel, Login, Postgres as Identity, Profile, StaffSessionStore,
};
use futures_util::FutureExt;
use serde_json::json;
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::sync::Arc;

struct HttpServer(tokio::task::JoinHandle<()>);
impl Drop for HttpServer {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Real Platform router/HTTP/PG; no Edge/TLS or IM Server/Core business test is claimed.
async fn http_sessions(
    pool: &PgPool,
    keys: Arc<flare_admin_http::StaffKeys>,
) -> anyhow::Result<()> {
    let state = flare_admin::AppState {
        file_bytes: Default::default(),
        pool: pool.clone(),
        trusted_proxies: Default::default(),
        deployment: flare_admin_iam::api::Deployment {
            mode: flare_admin_iam::api::AppMode::Multi,
            default_tenant_code: "business-a".into(),
            entry_hosts: vec!["console.fixture".into()],
        },
        captcha: flare_admin_iam::api::Captcha::default(),
        tasks: Default::default(),
        iam: flare_admin::bootstrap::wire::iam::host().unwrap(),
        staff_keys: keys.clone(),
        credential_sources: Vec::new(),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let _server = HttpServer(tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            flare_admin::router(state.clone(), state.pool.clone()),
        )
        .await;
    }));
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let login = client
        .post(format!("{url}/api/v1/admin/auth/session"))
        .header("host", "console.fixture")
        .header("origin", "https://console.fixture")
        .json(&json!({"username":"business_staff","password":"owned-replacement-password"}))
        .send()
        .await?;
    assert_eq!(login.status(), 200);
    let cookies: Vec<String> = login
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap().split(';').next().unwrap().to_owned())
        .collect();
    let cookie = cookies.join("; ");
    let body: serde_json::Value = login.json().await?;
    assert_eq!(body["data"]["roles"], json!(["2301"]));
    assert!(
        body["data"]["expires_in"]
            .as_u64()
            .is_some_and(|v| v > 0 && v < 900)
    );
    let csrf = body["data"]["csrf_token"].as_str().expect("csrf");
    let me = client
        .get(format!("{url}/api/v1/admin/me"))
        .header("host", "console.fixture")
        .header("cookie", &cookie)
        .send()
        .await?;
    assert_eq!(me.status(), 200);
    let me: serde_json::Value = me.json().await?;
    assert_eq!(me["data"]["preferences"], json!({}));
    // Preferences: only the sent keys are stored, unknown keys are refused, the session survives.
    let preferences = json!({"theme":"dark","tab_cache":true,"pinned_tabs":["jobs"]});
    let saved = client
        .put(format!("{url}/api/v1/admin/me/preferences"))
        .header("host", "console.fixture")
        .header("origin", "https://console.fixture")
        .header("cookie", &cookie)
        .header("x-csrf-token", csrf)
        .json(&preferences)
        .send()
        .await?;
    assert_eq!(saved.status(), 200);
    assert_eq!(
        saved.json::<serde_json::Value>().await?["data"],
        preferences
    );
    let refused = client
        .put(format!("{url}/api/v1/admin/me/preferences"))
        .header("host", "console.fixture")
        .header("origin", "https://console.fixture")
        .header("cookie", &cookie)
        .header("x-csrf-token", csrf)
        .json(&json!({"theme":"sepia"}))
        .send()
        .await?;
    assert!(refused.status().is_client_error());
    let me: serde_json::Value = client
        .get(format!("{url}/api/v1/admin/me"))
        .header("host", "console.fixture")
        .header("cookie", &cookie)
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(me["data"]["preferences"], preferences);
    let permissions = client
        .get(format!("{url}/api/v1/admin/me/permissions"))
        .header("host", "console.fixture")
        .header("cookie", &cookie)
        .send()
        .await?;
    assert_eq!(permissions.status(), 200);
    let permissions: serde_json::Value = permissions.json().await?;
    assert!(
        permissions["data"]
            .as_array()
            .is_some_and(|codes| codes.contains(&json!("admin:dictionaries")))
    );
    assert!(
        !permissions["data"]
            .as_array()
            .unwrap()
            .contains(&json!("admin:dictionaries:delete"))
    );
    // Credential changes without CSRF cannot dispatch through the production guard.
    let denied = client
        .post(format!("{url}/api/v1/admin/me/tokens"))
        .header("host", "console.fixture")
        .header("origin", "https://console.fixture")
        .header("cookie", &cookie)
        .json(&json!({"name":"http-business"}))
        .send()
        .await?;
    assert_eq!(denied.status(), 403);
    let token = client
        .post(format!("{url}/api/v1/admin/me/tokens"))
        .header("host", "console.fixture")
        .header("origin", "https://console.fixture")
        .header("cookie", &cookie)
        .header("x-csrf-token", csrf)
        .json(&json!({"name":"http-business"}))
        .send()
        .await?;
    assert_eq!(token.status(), 200);
    let token: serde_json::Value = token.json().await?;
    let pat = token["data"]["token"].as_str().expect("issued PAT");
    // The template has no introspection route: the PAT authenticates a normal request instead.
    let by_token = || {
        client
            .get(format!("{url}/api/v1/admin/me/permissions"))
            .header("host", "console.fixture")
            .bearer_auth(pat)
            .send()
    };
    let introspect = by_token().await?;
    assert_eq!(introspect.status(), 200);
    let introspect: serde_json::Value = introspect.json().await?;
    assert_eq!(
        introspect["data"], permissions["data"],
        "PAT carries the role grants"
    );
    let rotate = || {
        client
            .post(format!("{url}/api/v1/admin/auth/session/refresh"))
            .header("host", "console.fixture")
            .header("origin", "https://console.fixture")
            .header("cookie", &cookie)
            .header("x-csrf-token", csrf)
            .send()
    };
    let (a, b) = tokio::join!(rotate(), rotate());
    let a = a?;
    let b = b?;
    assert!((a.status() == 200 && b.status() == 401) || (a.status() == 401 && b.status() == 200));
    let winner = if a.status() == 200 { a } else { b };
    let next_cookie = winner
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap().split(';').next().unwrap())
        .collect::<Vec<_>>()
        .join("; ");
    let replay = client
        .get(format!("{url}/api/v1/admin/me"))
        .header("host", "console.fixture")
        .header("cookie", &cookie)
        .send()
        .await?;
    assert_eq!(replay.status(), 401);
    let logout = client
        .post(format!("{url}/api/v1/admin/auth/logout"))
        .header("host", "console.fixture")
        .header("origin", "https://console.fixture")
        .header("cookie", &next_cookie)
        .header("x-csrf-token", csrf)
        .send()
        .await?;
    assert_eq!(logout.status(), 200);
    let replay = client
        .get(format!("{url}/api/v1/admin/me"))
        .header("host", "console.fixture")
        .header("cookie", &next_cookie)
        .send()
        .await?;
    assert_eq!(replay.status(), 401);
    sqlx::query("UPDATE platform_iam.role_bindings SET expires_at=public.ms_now()-1 WHERE subject_id='2201'").execute(pool).await?;
    let expired = by_token().await?;
    assert_eq!(expired.status(), 401);
    println!(
        "Normal Platform HTTP login, role IDs, cookie/CSRF, PAT, refresh race, logout and role expiry PASS (no Edge/TLS)"
    );
    Ok(())
}

async fn business(pool: &PgPool) -> anyhow::Result<()> {
    initial_schema_fixture::create(pool).await?;
    let _id_lease = flare_admin_iam::api::initialize(pool.clone()).await?;
    // The catalog synchronizer already stored every code of the route table.
    sqlx::raw_sql("INSERT INTO platform_catalog.tenants(id,code,name,is_active) VALUES
        ('2101','business-a','Business A',true),('2102','business-b','Business B',true);
        INSERT INTO platform_iam.flare_iam_roles(id,tenant_id,scope_type,code,name,builtin_key) VALUES('2301','2101','tenant','viewer','Viewer','viewer');
        INSERT INTO platform_iam.tenant_permissions(tenant_id,permission_id) SELECT '2101',id FROM platform_iam.flare_iam_permissions WHERE code='admin:dictionaries';
        INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT '2301',id FROM platform_iam.flare_iam_permissions WHERE code='admin:dictionaries';").execute(pool).await?;
    let password = "owned-business-password";
    let hash = flare_admin_iam::api::hash_password(password).await?;
    sqlx::query("INSERT INTO platform_iam.flare_iam_employees(id,tenant_id,username,display_name,password_hash,is_active,attrs)
        VALUES('2201','2101','business_staff','Staff',$1,true,'{}'),('2202',NULL,'ordinary_platform_name','Platform',$1,true,'{}')")
        .bind(&hash).execute(pool).await?;
    sqlx::raw_sql("INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id,expires_at) VALUES('2201','2301','tenant','2101',public.ms_now()+60000);
        INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) SELECT '2202',id,'platform','' FROM platform_iam.flare_iam_roles WHERE builtin_key='platform_auditor';").execute(pool).await?;
    let keys = flare_admin_http::StaffKeys::from_signing_key(
        "iam-1",
        &ed25519_dalek::SigningKey::from_bytes(&[42; 32]),
    )?;
    let keys = Arc::new(keys);
    staff_crud(pool, keys.clone()).await?;
    let sessions = BoundStaffSessions::new(
        pool.clone(),
        keys.signer.clone(),
        keys.projection_keys.clone(),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    );
    let identity = Identity {
        pool: pool.clone(),
        host: flare_admin::bootstrap::wire::iam::host().unwrap(),
    };
    let actor = identity
        .credentials(&Login {
            username: "ordinary_platform_name".into(),
            password: password.into(),
            tenant_code: None,
            captcha_token: None,
        })
        .await?;
    assert_eq!(actor.role, "platform_auditor");
    assert!(
        sessions
            .login("2201", Some("2102"), password, "attempt")
            .await
            .is_err()
    );
    assert!(
        sessions
            .login("2201", Some("2101"), "wrong", "attempt")
            .await
            .is_err()
    );
    let first = sessions
        .login("2201", Some("2101"), password, "attempt")
        .await?;
    assert_eq!(first.identity.roles, ["2301"]);
    let verified = keys.verifier.verify_at(
        &first.access,
        first.refresh_lifetime.created_at_ms() as u64 / 1000,
    )?;
    assert!(verified.as_claims().exp - verified.as_claims().iat < 900);
    let current_version: i64 = sqlx::query_scalar(
        "SELECT version FROM platform_iam.flare_role_bundle_state WHERE singleton=1",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(first.identity.perm_v, current_version as u64);
    let pat = identity
        .issue_personal_token(
            &identity.authority("2201", Some("2101")).await?.actor(
                "2201",
                &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
            ),
            "fixture",
            &fingerprint("owned-test-pat"),
            first.access_expires_at_ms + 60000,
        )
        .await?;
    assert!(
        identity
            .personal_token_actor(
                &fingerprint("owned-test-pat"),
                flare_admin_kernel::api::time_ms::unix_millis_now()
            )
            .await?
            .is_some()
    );
    // A live session or token admits its own subject and scope only (credential_authority).
    let live = format!("session:{}", first.sid);
    let admitted = identity
        .credential_authority("2201", Some("2101"), &live)
        .await?;
    assert_eq!(admitted.role_ids, ["2301"]);
    assert_eq!(
        identity
            .credential_authority("2201", Some("2101"), &format!("pat:{}", pat.id))
            .await?
            .role_ids,
        ["2301"]
    );
    for (subject, tenant, credential) in [
        ("2201", None, live.as_str()),
        ("2202", Some("2101"), live.as_str()),
        ("2201", Some("2101"), "session:absent"),
        ("2201", Some("2101"), "pat:0"),
        ("2201", Some("2101"), "token:x"),
        ("2201", Some("2101"), "session:"),
    ] {
        assert!(
            identity
                .credential_authority(subject, tenant, credential)
                .await
                .is_err(),
            "{subject} {credential}"
        );
    }
    let (a, b) = tokio::join!(
        sessions.rotate(&first.refresh, &first.csrf, Some("2101")),
        sessions.rotate(&first.refresh, &first.csrf, Some("2101"))
    );
    assert_ne!(a.is_ok(), b.is_ok(), "one refresh winner");
    let rotated = a.or(b)?;
    sqlx::query("UPDATE platform_iam.flare_auth_refresh_sessions SET created_at=public.ms_now()-604800000+30000,last_rotated_at=public.ms_now()-1000 WHERE sid=$1")
        .bind(&rotated.sid).execute(pool).await?;
    let near_absolute = sessions
        .rotate(&rotated.refresh, &rotated.csrf, Some("2101"))
        .await?;
    assert!(
        near_absolute.access_expires_at_ms
            <= near_absolute.refresh_lifetime.absolute_expires_at_ms()
    );
    // The absolute deadline was set on the database clock above, so measure what is left of it
    // on that clock too: the database host's clock may run ahead of this process's.
    let database_now: i64 = sqlx::query_scalar("SELECT public.ms_now()")
        .fetch_one(pool)
        .await?;
    assert!(near_absolute.access_expires_at_ms - database_now <= 30000);
    assert!(
        identity
            .access_actor(&first.sid, &verified.as_claims().jti, "2201")
            .await?
            .is_none()
    );
    sessions.logout("2201", &near_absolute.sid).await?;
    assert!(
        sessions
            .rotate(&near_absolute.refresh, &near_absolute.csrf, Some("2101"))
            .await
            .is_err()
    );
    let fresh = sessions
        .login("2201", Some("2101"), password, "attempt")
        .await?;
    let actor = identity.authority("2201", Some("2101")).await?.actor(
        "2201",
        &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
    );
    sessions
        .update_profile(
            &actor,
            Profile {
                display_name: "Changed".into(),
                avatar: None,
                phone: None,
                email: None,
                password: Some("owned-replacement-password".into()),
                current_password: Some(password.into()),
            },
        )
        .await?;
    assert!(
        sessions
            .rotate(&fresh.refresh, &fresh.csrf, Some("2101"))
            .await
            .is_err()
    );
    assert!(
        identity
            .personal_token_actor(
                &fingerprint("owned-test-pat"),
                flare_admin_kernel::api::time_ms::unix_millis_now()
            )
            .await?
            .is_none()
    );
    assert_eq!(identity.list_personal_tokens("2201").await?[0].id, pat.id);
    sqlx::query("UPDATE platform_iam.role_bindings SET expires_at=public.ms_now()-1 WHERE subject_id='2201'").execute(pool).await?;
    assert!(
        sessions
            .login(
                "2201",
                Some("2101"),
                "owned-replacement-password",
                "attempt"
            )
            .await
            .is_err()
    );
    println!("Real role login/refresh/logout/password/PAT and expiry PASS");

    sqlx::query("UPDATE platform_iam.role_bindings SET expires_at=public.ms_now()+60000 WHERE subject_id='2201'").execute(pool).await?;
    http_sessions(pool, keys).await?;
    Ok(())
}

/// Target CRUD through the NORMAL HTTP router and actual PostgreSQL. Core remains a fixture.
async fn staff_crud(pool: &PgPool, keys: Arc<flare_admin_http::StaffKeys>) -> anyhow::Result<()> {
    use flare_admin_iam::api::BindingScope;
    use flare_admin_iam::api::{StaffManagementCommandHandler, UpdateEmployee};
    let password = "owned-crud-password";
    let hash = flare_admin_iam::api::hash_password(password).await?;
    sqlx::query("INSERT INTO platform_iam.flare_iam_employees(id,username,display_name,password_hash,attrs) VALUES('2501','crud_manager','Manager',$1,'{}')")
        .bind(hash).execute(pool).await?;
    sqlx::raw_sql("INSERT INTO platform_iam.role_bindings(subject_id,role_id,scope_type,scope_id) SELECT '2501',id,'platform','' FROM platform_iam.flare_iam_roles WHERE builtin_key='platform_admin';
        INSERT INTO platform_iam.flare_iam_role_permissions(role_id,permission_id) SELECT r.id,p.id FROM platform_iam.flare_iam_roles r CROSS JOIN platform_iam.flare_iam_permissions p WHERE r.builtin_key='platform_admin' ON CONFLICT DO NOTHING;
        INSERT INTO platform_iam.tenant_permissions(tenant_id,permission_id) SELECT '2101',id FROM platform_iam.flare_iam_permissions ON CONFLICT DO NOTHING;
        INSERT INTO platform_iam.flare_iam_roles(id,tenant_id,scope_type,code,name,builtin_key) VALUES('2302','2101','tenant','tenant_owner','Owner','tenant_owner');").execute(pool).await?;
    let state = flare_admin::AppState {
        file_bytes: Default::default(),
        pool: pool.clone(),
        trusted_proxies: Default::default(),
        deployment: flare_admin_iam::api::Deployment {
            mode: flare_admin_iam::api::AppMode::Multi,
            default_tenant_code: "business-a".into(),
            entry_hosts: vec!["console.fixture".into()],
        },
        captcha: flare_admin_iam::api::Captcha::default(),
        tasks: Default::default(),
        iam: flare_admin::bootstrap::wire::iam::host().unwrap(),
        staff_keys: keys.clone(),
        credential_sources: Vec::new(),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let _server = HttpServer(tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            flare_admin::router(state.clone(), state.pool.clone()),
        )
        .await;
    }));
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let login = client
        .post(format!("{url}/api/v1/admin/auth/session"))
        .header("host", "console.fixture")
        .header("origin", "https://console.fixture")
        .json(&json!({"username":"crud_manager","password":password}))
        .send()
        .await?;
    assert_eq!(login.status(), 200, "target manager login");
    let cookie = login
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|h| h.to_str().unwrap().split(';').next().unwrap())
        .collect::<Vec<_>>()
        .join("; ");
    let body: serde_json::Value = login.json().await?;
    let csrf = body["data"]["csrf_token"].as_str().unwrap().to_owned();
    let request = |method: reqwest::Method, path: String, body: serde_json::Value| {
        client
            .request(method, format!("{url}/api/v1/admin/rbac/{path}"))
            .header("host", "console.fixture")
            .header("origin", "https://console.fixture")
            .header("cookie", &cookie)
            .header("x-csrf-token", &csrf)
            .json(&body)
    };
    let created=request(reqwest::Method::POST,"employees?tenant_id=2101".into(),json!({"username":"crud_staff","display_name":"CRUD Staff","password":password,"avatar":"https://example.invalid/avatar.png"})).send().await?;
    assert_eq!(created.status(), 200, "employee create");
    let created: serde_json::Value = created.json().await?;
    let subject = created["data"]["id"].as_str().unwrap().to_owned();
    assert_eq!(created["data"]["tenant_id"], "2101");
    assert_eq!(created["data"]["must_change_password"], true);
    assert!(created["data"].get("password_hash").is_none());
    let rows: serde_json::Value = request(
        reqwest::Method::GET,
        "employees?tenant_id=2101&keyword=crud_staff&limit=1".into(),
        json!(null),
    )
    .send()
    .await?
    .json()
    .await?;
    assert_eq!(rows["data"].as_array().unwrap().len(), 1);
    assert_eq!(rows["data"][0]["id"], subject);
    let foreign = request(
        reqwest::Method::GET,
        format!("employees/{subject}?tenant_id=2102"),
        json!(null),
    )
    .send()
    .await?;
    assert_eq!(foreign.status(), 404, "cross tenant read");
    let role = request(
        reqwest::Method::POST,
        "roles?tenant_id=2101".into(),
        json!({"code":"crud_moderator","name":"Moderator"}),
    )
    .send()
    .await?;
    assert_eq!(role.status(), 200, "role create");
    let role: serde_json::Value = role.json().await?;
    let role_id = role["data"]["id"].as_str().unwrap().to_owned();
    let read: serde_json::Value = request(
        reqwest::Method::GET,
        format!("roles/{role_id}?tenant_id=2101"),
        json!(null),
    )
    .send()
    .await?
    .json()
    .await?;
    assert_eq!(read["data"]["scope_type"], "tenant");
    let roles: serde_json::Value = request(
        reqwest::Method::GET,
        "roles?tenant_id=2101".into(),
        json!(null),
    )
    .send()
    .await?
    .json()
    .await?;
    assert!(
        roles["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == role_id)
    );
    assert_eq!(
        request(
            reqwest::Method::PUT,
            format!("roles/{role_id}?tenant_id=2101"),
            json!({"code":"crud_moderator","name":"Renamed"})
        )
        .send()
        .await?
        .status(),
        200
    );
    assert_eq!(
        request(
            reqwest::Method::PUT,
            format!("roles/{role_id}/permissions?tenant_id=2101"),
            json!({"permission_codes":["admin:dictionaries"]})
        )
        .send()
        .await?
        .status(),
        200
    );
    assert_eq!(
        request(
            reqwest::Method::PUT,
            format!("roles/{role_id}/permissions?tenant_id=2101"),
            json!({"permission_codes":["unknown:permission"]})
        )
        .send()
        .await?
        .status(),
        403
    );
    let permissions: serde_json::Value = request(
        reqwest::Method::GET,
        format!("roles/{role_id}/permissions?tenant_id=2101"),
        json!(null),
    )
    .send()
    .await?
    .json()
    .await?;
    assert_eq!(permissions["data"], json!(["admin:dictionaries"]));
    let expires = flare_admin_kernel::api::time_ms::unix_millis_now() + 60000;
    let binding = || json!({"role_id":role_id,"expires_at":expires});
    let grant = request(
        reqwest::Method::POST,
        format!("employees/{subject}/roles?tenant_id=2101"),
        binding(),
    )
    .send()
    .await?;
    assert_eq!(grant.status(), 200, "real binding grant");
    let repeat: serde_json::Value = request(
        reqwest::Method::POST,
        format!("employees/{subject}/roles?tenant_id=2101"),
        binding(),
    )
    .send()
    .await?
    .json()
    .await?;
    assert_eq!(repeat["data"]["changed"], false, "idempotent binding");
    let list: serde_json::Value = request(
        reqwest::Method::GET,
        format!("employees/{subject}/roles?tenant_id=2101"),
        json!(null),
    )
    .send()
    .await?
    .json()
    .await?;
    assert_eq!(list["data"][0]["role_id"], role_id);
    assert_eq!(list["data"][0]["expires_at"], expires);
    let unbound: serde_json::Value = request(
        reqwest::Method::POST,
        "roles?tenant_id=2101".into(),
        json!({"code":"temporary_auditor","name":"Temporary"}),
    )
    .send()
    .await?
    .json()
    .await?;
    let unbound_id = unbound["data"]["id"].as_str().unwrap();
    assert_eq!(
        request(
            reqwest::Method::POST,
            format!("employees/{subject}/roles?tenant_id=2101"),
            json!({"role_id":unbound_id})
        )
        .send()
        .await?
        .status(),
        200
    );
    assert_eq!(
        request(
            reqwest::Method::DELETE,
            format!("employees/{subject}/roles?tenant_id=2101"),
            json!({"role_id":unbound_id})
        )
        .send()
        .await?
        .status(),
        200
    );
    assert_eq!(
        request(
            reqwest::Method::DELETE,
            format!("roles/{unbound_id}?tenant_id=2101"),
            json!(null)
        )
        .header("x-audit-reason", "unused%20role")
        .send()
        .await?
        .status(),
        200
    );
    let sessions = BoundStaffSessions::new(
        pool.clone(),
        keys.signer.clone(),
        keys.projection_keys.clone(),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    );
    let first = sessions
        .login(&subject, Some("2101"), password, "crud")
        .await?;
    assert!(first.identity.must_change_password);
    assert!(
        first.identity.roles.is_empty(),
        "new account cannot bypass mandatory password change"
    );
    let identity = Identity {
        pool: pool.clone(),
        host: flare_admin::bootstrap::wire::iam::host().unwrap(),
    };
    let subject_actor = identity.authority(&subject, Some("2101")).await?.actor(
        &subject,
        &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
    );
    sessions
        .update_profile(
            &subject_actor,
            Profile {
                display_name: "CRUD Staff".into(),
                avatar: None,
                phone: None,
                email: None,
                password: Some("owned-crud-changed-password".into()),
                current_password: Some(password.into()),
            },
        )
        .await?;
    let issued = sessions
        .login(
            &subject,
            Some("2101"),
            "owned-crud-changed-password",
            "crud",
        )
        .await?;
    assert_eq!(
        issued.identity.roles.as_slice(),
        std::slice::from_ref(&role_id)
    );
    assert!(issued.access_expires_at_ms <= expires);
    let no_change_version: i64 = sqlx::query_scalar(
        "SELECT version FROM platform_iam.flare_role_bundle_state WHERE singleton=1",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(
        request(
            reqwest::Method::PUT,
            format!("roles/{role_id}/permissions?tenant_id=2101"),
            json!({"permission_codes":["admin:dictionaries"]})
        )
        .send()
        .await?
        .status(),
        200
    );
    assert_eq!(
        request(
            reqwest::Method::PUT,
            format!("employees/{subject}?tenant_id=2101"),
            json!({"is_active":true})
        )
        .send()
        .await?
        .status(),
        200
    );
    let no_change_verified = keys
        .verifier
        .verify_at(
            &issued.access,
            u64::try_from(flare_admin_kernel::api::time_ms::unix_millis_now() / 1000)?,
        )
        .unwrap();
    assert!(
        identity
            .access_actor(&issued.sid, &no_change_verified.as_claims().jti, &subject)
            .await?
            .is_some(),
        "unchanged grants/status must not log users out"
    );
    let repeated_version: i64 = sqlx::query_scalar(
        "SELECT version FROM platform_iam.flare_role_bundle_state WHERE singleton=1",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(
        no_change_version, repeated_version,
        "no redundant publication on unchanged commands"
    );
    let grants: serde_json::Value = request(
        reqwest::Method::GET,
        format!("employees/{subject}/permissions?tenant_id=2101"),
        json!(null),
    )
    .send()
    .await?
    .json()
    .await?;
    assert!(
        grants["data"]
            .as_array()
            .unwrap()
            .contains(&json!("admin:dictionaries"))
    );
    // Revocation is persisted in the SAME normal CRUD transaction as new grants.
    assert_eq!(
        request(
            reqwest::Method::PUT,
            format!("roles/{role_id}/permissions?tenant_id=2101"),
            json!({"permission_codes":[]})
        )
        .send()
        .await?
        .status(),
        200
    );
    let verified = keys
        .verifier
        .verify_at(
            &issued.access,
            u64::try_from(flare_admin_kernel::api::time_ms::unix_millis_now() / 1000)?,
        )
        .unwrap();
    assert!(
        identity
            .access_actor(&issued.sid, &verified.as_claims().jti, &subject)
            .await?
            .is_none(),
        "old access JTI rejected immediately"
    );
    assert_eq!(
        request(
            reqwest::Method::PUT,
            format!("roles/{role_id}/permissions?tenant_id=2101"),
            json!({"permission_codes":["admin:dictionaries"]})
        )
        .send()
        .await?
        .status(),
        200
    );
    assert_eq!(
        request(
            reqwest::Method::PUT,
            format!("employees/{subject}?tenant_id=2101"),
            json!({"display_name":"Updated","email":"test@example.invalid"})
        )
        .send()
        .await?
        .status(),
        200
    );
    assert_eq!(
        request(
            reqwest::Method::PUT,
            format!("employees/{subject}?tenant_id=2101"),
            json!({"attrs":{"must_change_password":false}})
        )
        .send()
        .await?
        .status(),
        422
    );
    assert_eq!(
        request(
            reqwest::Method::POST,
            format!("employees/{subject}/password?tenant_id=2101"),
            json!({"password":"owned-reset-password"})
        )
        .send()
        .await?
        .status(),
        200
    );
    assert_eq!(
        request(
            reqwest::Method::POST,
            format!("employees/{subject}/roles?tenant_id=2101"),
            json!({"role_id":"2302","expires_at":expires})
        )
        .send()
        .await?
        .status(),
        400,
        "owner expiry refused"
    );
    assert_eq!(
        request(
            reqwest::Method::POST,
            format!("employees/{subject}/roles?tenant_id=2101"),
            json!({"role_id":"2302"})
        )
        .send()
        .await?
        .status(),
        200
    );
    assert_eq!(
        request(
            reqwest::Method::DELETE,
            format!("employees/{subject}/roles?tenant_id=2101"),
            json!({"role_id":"2302"})
        )
        .send()
        .await?
        .status(),
        409,
        "last owner revoke"
    );
    assert_eq!(
        request(
            reqwest::Method::PUT,
            format!("employees/{subject}?tenant_id=2101"),
            json!({"is_active":false})
        )
        .header("x-audit-reason", "staff%20left")
        .send()
        .await?
        .status(),
        409,
        "last owner disable"
    );
    assert_eq!(
        request(
            reqwest::Method::DELETE,
            format!("employees/{subject}?tenant_id=2101"),
            json!(null)
        )
        .header("x-audit-reason", "staff%20left")
        .send()
        .await?
        .status(),
        409,
        "last owner delete"
    );
    assert_eq!(
        request(
            reqwest::Method::DELETE,
            "roles/2302?tenant_id=2101".into(),
            json!(null)
        )
        .header("x-audit-reason", "builtin%20role")
        .send()
        .await?
        .status(),
        409,
        "immutable builtin"
    );
    // Add a second owner, then concurrently disable both: publisher fencing permits just one.
    let other: serde_json::Value = request(
        reqwest::Method::POST,
        "employees?tenant_id=2101".into(),
        json!({"username":"crud_owner2","display_name":"Second Owner","password":password}),
    )
    .send()
    .await?
    .json()
    .await?;
    let other = other["data"]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        request(
            reqwest::Method::POST,
            format!("employees/{other}/roles?tenant_id=2101"),
            json!({"role_id":"2302"})
        )
        .send()
        .await?
        .status(),
        200
    );
    let (a, b) = tokio::join!(
        request(
            reqwest::Method::PUT,
            format!("employees/{subject}?tenant_id=2101"),
            json!({"is_active":false})
        )
        .header("x-audit-reason", "owner%20rotation")
        .send(),
        request(
            reqwest::Method::PUT,
            format!("employees/{other}?tenant_id=2101"),
            json!({"is_active":false})
        )
        .header("x-audit-reason", "owner%20rotation")
        .send()
    );
    let mut statuses = [a?.status().as_u16(), b?.status().as_u16()];
    statuses.sort();
    assert_eq!(
        statuses,
        [200, 409],
        "one active owner survives concurrent changes"
    );
    // A durable publication fault aborts the ENTIRE role write.
    struct FailedOutbox;
    #[async_trait::async_trait]
    impl flare_admin_iam::api::ProjectionOutbox for FailedOutbox {
        async fn next_version(
            &self,
            _: &mut flare_admin_kernel::api::InTx<'_>,
        ) -> flare_admin_kernel::api::Result<i64> {
            Err(flare_admin_kernel::api::Error::Unavailable)
        }
        async fn insert_role_bundle(
            &self,
            _: &mut flare_admin_kernel::api::InTx<'_>,
            _: i64,
            _: &serde_json::Value,
        ) -> flare_admin_kernel::api::Result<()> {
            Err(flare_admin_kernel::api::Error::Unavailable)
        }
    }
    let actor = Identity {
        pool: pool.clone(),
        host: flare_admin::bootstrap::wire::iam::host().unwrap(),
    }
    .authority("2501", None)
    .await?
    .actor(
        "2501",
        &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
    );
    let failing = StaffManagementCommandHandler::new(
        pool.clone(),
        keys.projection_keys.clone(),
        flare_admin_iam::api::IamHost {
            outbox: Arc::new(FailedOutbox),
            ..flare_admin::bootstrap::wire::iam::host().unwrap()
        },
    );
    assert!(
        failing
            .set_permissions(&actor, &BindingScope::tenant("2101")?, &role_id, vec![])
            .await
            .is_err()
    );
    let actual: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM platform_iam.flare_iam_role_permissions WHERE role_id=$1",
    )
    .bind(&role_id)
    .fetch_one(pool)
    .await?;
    assert_eq!(actual, 1, "no half-written permission set");
    assert_eq!(
        request(
            reqwest::Method::DELETE,
            format!("roles/{role_id}?tenant_id=2101"),
            json!(null)
        )
        .header("x-audit-reason", "custom%20role%20retired")
        .send()
        .await?
        .status(),
        200,
        "custom role deletion removes real bindings"
    );
    // Re-enable the disabled owner; then remove the primary owner and its credentials/bindings.
    let store = StaffManagementCommandHandler::new(
        pool.clone(),
        keys.projection_keys.clone(),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    );
    store
        .update_employee(
            &actor,
            &BindingScope::tenant("2101")?,
            &other,
            UpdateEmployee {
                is_active: Some(true),
                ..Default::default()
            },
            false,
        )
        .await?;
    store
        .update_employee(
            &actor,
            &BindingScope::tenant("2101")?,
            &subject,
            UpdateEmployee {
                is_active: Some(true),
                ..Default::default()
            },
            false,
        )
        .await?;
    store
        .change_binding(
            &actor,
            &BindingScope::tenant("2101")?,
            &subject,
            flare_admin_iam::api::NewBinding {
                role_id: "2302".into(),
                expires_at: None,
            },
            true,
        )
        .await?;
    store
        .delete_employee(&actor, &BindingScope::tenant("2101")?, &subject)
        .await?;
    assert_eq!(
        request(
            reqwest::Method::GET,
            format!("employees/{subject}?tenant_id=2101"),
            json!(null)
        )
        .send()
        .await?
        .status(),
        404
    );
    // Existing low-privilege platform account cannot impersonate the manager through actor labels.
    let mut limited = Identity {
        pool: pool.clone(),
        host: flare_admin::bootstrap::wire::iam::host().unwrap(),
    }
    .authority("2202", None)
    .await?
    .actor(
        "2202",
        &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
    );
    limited.role = "platform_admin".into();
    assert!(matches!(
        store
            .delete_employee(&limited, &BindingScope::tenant("2101")?, &other)
            .await,
        Err(flare_admin_kernel::api::Error::Forbidden)
    ));
    println!(
        "Target staff/role/binding HTTP CRUD, scope, owner concurrency and durable rollback PASS"
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires an explicitly supplied local PostgreSQL maintenance endpoint"]
async fn staff_identity_business_on_fresh_owned_pg() {
    let url =
        std::env::var("FLARE_FUNCTIONAL_PG_ADMIN_URL").expect("local PG fixture URL required");
    let options: PgConnectOptions = url.parse().expect("valid local fixture endpoint");
    assert!(matches!(
        options.get_host(),
        "127.0.0.1" | "localhost" | "::1"
    ));
    assert_eq!(options.get_database(), Some("postgres"));
    assert!(!options.get_username().is_empty());
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options.clone())
        .await
        .expect("owned local PG unavailable");
    let database = format!("flare_functional_{}", uuid::Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {database}"))
        .execute(&admin)
        .await
        .expect("create owned fixture");
    let pool = PgPoolOptions::new()
        .max_connections(8)
        .connect_with(options.database(&database))
        .await
        .expect("fixture connection");
    let result = std::panic::AssertUnwindSafe(business(&pool))
        .catch_unwind()
        .await;
    pool.close().await;
    // Only this invocation's random database: aborted HTTP tasks can briefly retain a connection.
    let cleanup = sqlx::query(&format!("DROP DATABASE {database} WITH (FORCE)"))
        .execute(&admin)
        .await;
    admin.close().await;
    if let Err(error) = cleanup {
        panic!(
            "remove newly created fixture failed; SQLSTATE={}",
            error
                .as_database_error()
                .and_then(|e| e.code())
                .map(|c| c.into_owned())
                .unwrap_or_else(|| "cleanup".into())
        );
    }
    match result {
        Ok(Ok(())) => {}
        Ok(Err(error)) => panic!(
            "staff identity business regression failed; SQLSTATE={}",
            error
                .downcast_ref::<sqlx::Error>()
                .and_then(|e| e.as_database_error())
                .and_then(|e| e.code())
                .map(|c| c.into_owned())
                .unwrap_or_else(|| "functional".into())
        ),
        Err(panic) => std::panic::resume_unwind(panic),
    }
}
