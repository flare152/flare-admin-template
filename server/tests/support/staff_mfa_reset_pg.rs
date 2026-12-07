use super::{Check, advance, checked, now, otp, require};
use flare_admin_iam::api::NewBinding;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use flare_admin_http::StaffKeys;
use flare_admin_iam::api::BindingScope;
use flare_admin_iam::api::{
    BoundStaffSessions, CreateEmployee, MfaCipher, Postgres, StaffManagementCommandHandler,
    StaffManagementQueryHandler,
};
use sqlx::PgPool;
use std::sync::Arc;

const PASSWORD: &str = "owned-bootstrap-password";

async fn enroll(
    pool: &PgPool,
    sessions: &BoundStaffSessions,
    subject: &str,
    sid: &str,
) -> Check<Vec<u8>> {
    let pending = checked(
        sessions
            .begin_mfa_enrollment(
                subject,
                None,
                sid,
                PASSWORD,
                flare_admin_iam::api::Authenticator::Flare,
            )
            .await,
        "reset fixture enrollment",
    )?;
    let seed = pending
        .uri
        .expose_once(|uri| {
            let key = uri.split("secret=").nth(1)?.split('&').next()?;
            base32::decode(base32::Alphabet::RFC4648 { padding: false }, key)
        })
        .ok_or("reset fixture seed")?;
    checked(
        sessions
            .confirm_mfa_enrollment(subject, None, sid, &otp(&seed, now(pool).await?))
            .await,
        "reset fixture MFA confirm",
    )?;
    Ok(seed)
}

pub async fn run(pool: &PgPool, keys: &StaffKeys, owner_id: &str) -> Check<()> {
    let manager = StaffManagementCommandHandler::new(
        pool.clone(),
        keys.projection_keys.clone(),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    );
    let sessions = BoundStaffSessions::new(
        pool.clone(),
        keys.signer.clone(),
        keys.projection_keys.clone(),
        flare_admin::bootstrap::wire::iam::host().unwrap(),
    )
    .with_mfa_cipher(Some(Arc::new(checked(
        MfaCipher::from_base64(&STANDARD.encode([73; 32])),
        "reset fixture MFA cipher",
    )?)));
    let owner = checked(
        (Postgres {
            pool: pool.clone(),
            host: flare_admin::bootstrap::wire::iam::host().unwrap(),
        })
        .authority(owner_id, None)
        .await,
        "reset fixture authority",
    )?
    .actor(
        owner_id,
        &flare_admin::bootstrap::wire::iam::host().unwrap().catalog,
    );
    let scope = BindingScope::Platform;
    let target = checked(
        manager
            .create_employee(
                &owner,
                &scope,
                CreateEmployee {
                    username: "mfa_reset_target".into(),
                    display_name: "MFA reset target".into(),
                    password: PASSWORD.into(),
                    avatar: None,
                    phone: None,
                    email: None,
                },
            )
            .await,
        "reset fixture employee",
    )?;
    let target_id = target["id"].as_str().ok_or("reset fixture employee id")?;
    let role_id = checked(
        sqlx::query_scalar(
            "SELECT id FROM platform_iam.flare_iam_roles WHERE builtin_key='platform_auditor'",
        )
        .fetch_one(pool)
        .await,
        "reset fixture role",
    )?;
    checked(
        manager
            .change_binding(
                &owner,
                &scope,
                target_id,
                NewBinding {
                    role_id,
                    expires_at: None,
                },
                false,
            )
            .await,
        "reset fixture role assignment",
    )?;
    checked(
        sqlx::query("UPDATE platform_iam.flare_iam_employees SET attrs=attrs-'must_change_password' WHERE id=$1")
            .bind(target_id).execute(pool).await,
        "reset established target",
    )?;
    let employee_session = checked(
        sessions
            .login(target_id, None, PASSWORD, "reset-target")
            .await,
        "reset target session",
    )?;
    let old_seed = enroll(pool, &sessions, target_id, &employee_session.sid).await?;
    let operator = checked(
        sessions
            .login(owner_id, None, PASSWORD, "reset-operator")
            .await,
        "reset operator session",
    )?;
    require(
        manager
            .reset_mfa(&owner, &scope, &operator.sid, target_id)
            .await
            .is_err(),
        "MFR001 operator without MFA refused",
    )?;
    let owner_seed = enroll(pool, &sessions, owner_id, &operator.sid).await?;
    require(
        manager
            .reset_mfa(&owner, &scope, &operator.sid, owner_id)
            .await
            .is_err(),
        "MFR002 self-reset refused",
    )?;
    advance(pool, 300_001).await?;
    require(
        manager
            .reset_mfa(&owner, &scope, &operator.sid, target_id)
            .await
            .is_err(),
        "MFR003 stale verification refused",
    )?;
    checked(
        sessions
            .verify_mfa(
                owner_id,
                None,
                &operator.sid,
                &otp(&owner_seed, now(pool).await?),
            )
            .await,
        "reset current operator verification",
    )?;
    require(
        checked(
            manager
                .reset_mfa(&owner, &scope, &operator.sid, target_id)
                .await,
            "reset target MFA",
        )?,
        "MFR004 target binding reset",
    )?;
    let after = checked(
        StaffManagementQueryHandler::new(
            pool.clone(),
            flare_admin::bootstrap::wire::iam::host().unwrap(),
        )
        .employee(&owner, &scope, target_id)
        .await,
        "reset target state",
    )?;
    require(
        after["mfa_state"] == "unbound",
        "MFR005 reset status is unbound",
    )?;
    let revoked: bool = checked(
        sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM platform_iam.flare_auth_refresh_sessions WHERE sid=$1")
            .bind(&employee_session.sid).fetch_one(pool).await,
        "reset target session revocation",
    )?;
    require(revoked, "MFR006 old target session revoked")?;
    require(
        !checked(
            manager
                .reset_mfa(&owner, &scope, &operator.sid, target_id)
                .await,
            "repeated reset",
        )?,
        "MFR007 unchanged for an already unbound employee",
    )?;
    let new_session = checked(
        sessions
            .login(target_id, None, PASSWORD, "reset-rebind")
            .await,
        "reset target can sign in",
    )?;
    let new_seed = enroll(pool, &sessions, target_id, &new_session.sid).await?;
    require(
        old_seed != new_seed,
        "MFR008 employee rebinds with a new secret",
    )
}
