use crate::{
    AppState,
    error::{ApiError, ApiResult, ok, required},
    guard::Actor,
};
use axum::{
    Json,
    extract::{Extension, State},
    http::HeaderMap,
};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

pub fn fingerprint(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}
pub fn bearer(headers: &HeaderMap) -> Result<String, ApiError> {
    iam_rbac_axum::bearer_token_from_headers(headers).map_err(|_| ApiError::unauthorized())
}
#[derive(Deserialize)]
pub struct Login {
    username: String,
    password: String,
    tenant_code: Option<String>,
}
pub async fn login(
    State(s): State<AppState>,
    Json(b): Json<Login>,
) -> Result<axum::response::Response, ApiError> {
    required(&b.username, "用户名", 128)?;
    required(&b.password, "密码", 256)?;
    // Persistent account throttle also works across API instances.
    let key = format!(
        "{}:{}",
        b.tenant_code.as_deref().unwrap_or("").to_lowercase(),
        b.username.trim().to_lowercase()
    );
    let attempts: i32 = sqlx::query_scalar("INSERT INTO sys_login_attempts(key,attempts,window_at) VALUES($1,1,ms_now()) ON CONFLICT(key) DO UPDATE SET attempts=CASE WHEN sys_login_attempts.window_at < ms_now()-300000 THEN 1 ELSE sys_login_attempts.attempts+1 END, window_at=CASE WHEN sys_login_attempts.window_at < ms_now()-300000 THEN ms_now() ELSE sys_login_attempts.window_at END RETURNING attempts").bind(&key).fetch_one(&s.pool).await?;
    if attempts > 10 {
        return Err(ApiError(
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            "尝试次数过多，请 5 分钟后重试".into(),
        ));
    }
    let e = s
        .iam()
        .authenticate_employee(
            &b.username,
            &b.password,
            b.tenant_code.as_deref(),
            Some("superAdmin"),
        )
        .await
        .map_err(|_| ApiError::unauthorized())?;
    if let Some(t) = &e.tenant_id {
        let active: bool = sqlx::query_scalar("SELECT is_active FROM iam_tenants WHERE id=$1")
            .bind(t)
            .fetch_one(&s.pool)
            .await?;
        if !active {
            return Err(ApiError::forbidden());
        }
    }
    let role = if e.tenant_id.is_none() {
        "super_admin"
    } else {
        "admin"
    };
    let token = s
        .jwt
        .issue(&e.id, role, e.tenant_id.as_deref())
        .map_err(|_| ApiError::unauthorized())?;
    sqlx::query("INSERT INTO sys_auth_sessions(token_hash,user_id,expires_at) VALUES($1,$2,ms_now()+3600000)").bind(fingerprint(&token)).bind(&e.id).execute(&s.pool).await?;
    sqlx::query("DELETE FROM sys_login_attempts WHERE key=$1")
        .bind(key)
        .execute(&s.pool)
        .await?;
    use axum::response::IntoResponse;
    let mut response =
        ok(json!({"access_token":token,"token_type":"Bearer","expires_in":3600}))?.into_response();
    response.extensions_mut().insert(Actor {
        id: e.id,
        name: e.username,
        tenant_id: e.tenant_id,
        role: role.into(),
    });
    Ok(response)
}
pub async fn refresh(State(s): State<AppState>, headers: HeaderMap) -> ApiResult {
    let old = bearer(&headers)?;
    let actor = crate::guard::authenticate(&s, &headers).await?;
    let token = s
        .jwt
        .issue(&actor.id, &actor.role, actor.tenant_id.as_deref())
        .map_err(|_| ApiError::unauthorized())?;
    let mut tx = s.pool.begin().await?;
    let n = sqlx::query("DELETE FROM sys_auth_sessions WHERE token_hash=$1")
        .bind(fingerprint(&old))
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if n != 1 {
        return Err(ApiError::unauthorized());
    }
    sqlx::query("INSERT INTO sys_auth_sessions(token_hash,user_id,expires_at) VALUES($1,$2,ms_now()+3600000)").bind(fingerprint(&token)).bind(&actor.id).execute(&mut *tx).await?;
    tx.commit().await?;
    ok(json!({"access_token":token,"token_type":"Bearer","expires_in":3600}))
}
pub async fn logout(State(s): State<AppState>, headers: HeaderMap) -> ApiResult {
    sqlx::query("DELETE FROM sys_auth_sessions WHERE token_hash=$1")
        .bind(fingerprint(&bearer(&headers)?))
        .execute(&s.pool)
        .await?;
    ok(json!("ok"))
}
pub async fn me(State(s): State<AppState>, Extension(a): Extension<Actor>) -> ApiResult {
    let e = s
        .iam()
        .get_employee(&a.id, a.tenant_id.as_deref())
        .await?
        .ok_or_else(ApiError::missing)?;
    ok(
        json!({"id":e.id,"username":e.username,"name":e.display_name,"display_name":e.display_name,"avatar":e.avatar,"phone":e.phone,"email":e.email,"account_kind":"employee","tenant_id":a.tenant_id}),
    )
}
#[derive(Deserialize)]
pub struct Profile {
    display_name: String,
    avatar: Option<String>,
    phone: Option<String>,
    email: Option<String>,
    password: Option<String>,
}
pub async fn update_me(
    State(s): State<AppState>,
    Extension(a): Extension<Actor>,
    Json(b): Json<Profile>,
) -> ApiResult {
    required(&b.display_name, "姓名", 128)?;
    let password = if let Some(p) = b.password.filter(|p| !p.is_empty()) {
        if p.len() < 12 || p.len() > 256 {
            return Err(ApiError::bad("密码长度须为 12–256 字节"));
        }
        Some(iam_core::crypto::hash_password(&p)?)
    } else {
        None
    };
    let mut tx = s.pool.begin().await?;
    sqlx::query("UPDATE iam_employees SET display_name=$2,avatar=COALESCE($3,avatar),phone=COALESCE($4,phone),email=COALESCE($5,email),password_hash=COALESCE($6,password_hash) WHERE id=$1").bind(&a.id).bind(b.display_name).bind(b.avatar).bind(b.phone).bind(b.email).bind(password).execute(&mut *tx).await?;
    tx.commit().await?;
    me(State(s), Extension(a)).await
}
