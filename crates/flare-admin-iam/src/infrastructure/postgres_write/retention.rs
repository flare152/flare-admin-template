use flare_admin_kernel::Result;
use serde_json::{Value, json};

/// Login throttle windows older than a day.
pub async fn prune_login_attempts(pool: &sqlx::PgPool) -> Result<u64> {
    Ok(sqlx::query(
        "DELETE FROM platform_iam.flare_login_attempts WHERE window_at < ms_now()-86400000",
    )
    .execute(pool)
    .await
    .map_err(flare_admin_kernel::persistence::map_error)?
    .rows_affected())
}

/// Cookie staff sessions: expired access revocations, ended or absolutely expired refresh
/// families, and personal tokens past their 30-day history window.
pub async fn prune_staff_sessions(pool: &sqlx::PgPool) -> Result<Value> {
    let revocations = sqlx::query(
        "DELETE FROM platform_iam.flare_auth_session_revocations WHERE expires_at < ms_now()",
    )
    .execute(pool)
    .await
    .map_err(flare_admin_kernel::persistence::map_error)?
    .rows_affected();
    let families = sqlx::query(
        "DELETE FROM platform_iam.flare_auth_refresh_sessions WHERE revoked_at IS NOT NULL OR created_at < ms_now()-$1",
    )
    .bind(crate::domain::aggregate::refresh_lifetime::REFRESH_ABSOLUTE_TTL_MS + 86_400_000)
    .execute(pool)
    .await
    .map_err(flare_admin_kernel::persistence::map_error)?
    .rows_affected();
    let tokens = sqlx::query(
        "DELETE FROM platform_iam.flare_auth_personal_tokens WHERE COALESCE(revoked_at, expires_at) < ms_now()-$1",
    )
    .bind(crate::application::handlers::command::staff_sessions::PAT_HISTORY_MS)
    .execute(pool)
    .await
    .map_err(flare_admin_kernel::persistence::map_error)?
    .rows_affected();
    Ok(json!({"revocations": revocations, "families": families, "personal_tokens": tokens}))
}

/// Role-change events a consumer acknowledged, and any older than seven days.
pub async fn prune_role_change_events(pool: &sqlx::PgPool) -> Result<u64> {
    Ok(sqlx::query(
        "DELETE FROM platform_iam.role_change_events WHERE acknowledged_at IS NOT NULL OR created_at < ms_now()-604800000",
    )
    .execute(pool)
    .await
    .map_err(flare_admin_kernel::persistence::map_error)?
    .rows_affected())
}
