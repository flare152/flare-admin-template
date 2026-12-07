//! JIT requests resolve to the SAME real binding writer and persisted publisher.
use super::*;
use crate::domain::aggregate::jit::JitElevation;

use crate::infrastructure::postgres_write::rbac::pg::role_bindings;
use crate::{
    domain::{
        Actor,
        aggregate::jit::{JitDecision, REQUEST_LIFETIME_MS},
    },
    infrastructure::postgres_write::staff_management,
};
use serde_json::Value;
fn scope(tenant: Option<&str>) -> Result<BindingScope> {
    tenant
        .map(BindingScope::tenant)
        .transpose()
        .map_err(|_| Error::Forbidden)
        .map(|s| s.unwrap_or(BindingScope::Platform))
}
async fn assurance(tx: &mut Transaction<'_, Postgres>, actor: &Actor, sid: &str) -> Result<i64> {
    let (now, _) =
        super::mfa::lock_interactive(tx, &actor.id, actor.tenant_id.as_deref(), sid, false).await?;
    if !super::mfa::enabled_in_tx(tx, &actor.id).await? {
        return Err(Error::Forbidden);
    }
    super::mfa::require_fresh_in_tx(tx, &actor.id, actor.tenant_id.as_deref(), sid).await?;
    Ok(now)
}
async fn role_snapshot(
    tx: &mut Transaction<'_, Postgres>,
    role: &str,
    scope: &BindingScope,
) -> Result<Value> {
    sqlx::query_scalar("SELECT jsonb_build_object('id',r.id,'name',r.name,'code',r.code,'builtin_key',r.builtin_key,
      'permissions',COALESCE((SELECT jsonb_agg(p.code ORDER BY p.code) FROM platform_iam.flare_iam_role_permissions rp JOIN platform_iam.flare_iam_permissions p ON p.id=rp.permission_id WHERE rp.role_id=r.id),'[]'::jsonb))
      FROM platform_iam.flare_iam_roles r WHERE r.id=$1 AND r.scope_type=$2 AND COALESCE(r.tenant_id,'')=$3
      AND COALESCE(r.builtin_key,'') NOT IN ('platform_admin','tenant_owner')")
      .bind(role).bind(scope.kind()).bind(scope.id()).fetch_optional(&mut **tx).await.map_err(|_|Error::Unavailable)?.ok_or(Error::Forbidden)
}
const VIEW:&str="jsonb_build_object('id',j.id,'subject_id',j.subject_id,'tenant_id',NULLIF(j.scope_id,''),'role_id',j.role_id,'role',j.role_snapshot,
 'duration_minutes',j.duration_minutes,'reason',j.reason,'status',CASE WHEN j.status='pending' AND j.request_expires_at<=public.ms_now() THEN 'expired'
 WHEN j.status='approved' AND j.binding_expires_at<=public.ms_now() THEN 'expired' ELSE j.status END,
 'created_at',j.created_at,'request_expires_at',j.request_expires_at,'decided_by',j.decided_by,'decided_at',j.decided_at,'decision_reason',j.decision_reason,'binding_expires_at',j.binding_expires_at)";
async fn view(tx: &mut Transaction<'_, Postgres>, id: &str) -> Result<Value> {
    sqlx::query_scalar(&format!(
        "SELECT {VIEW} FROM platform_iam.staff_jit_requests j WHERE j.id=$1"
    ))
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| Error::Unavailable)
}
async fn audit(
    tx: &mut Transaction<'_, Postgres>,
    actor: &Actor,
    scope: &BindingScope,
    id: &str,
    action: &str,
) -> Result<()> {
    flare_admin_audit::api::transaction::record(
        &mut flare_admin_kernel::InTx::of(tx),
        &actor.id,
        (scope.kind() == "tenant").then_some(scope.id()),
        None,
        "staff_jit",
        id,
        action,
    )
    .await
}
impl BoundStaffSessions {
    pub async fn request_jit(
        &self,
        actor: &Actor,
        sid: &str,
        input: JitElevation,
    ) -> Result<Value> {
        input.validate()?;
        let mut tx = self.transaction().await?;
        RoleBundleTransaction::lock(&mut tx).await?;
        let now = assurance(&mut tx, actor, sid).await?;
        let target = scope(actor.tenant_id.as_deref())?;
        let snapshot = role_snapshot(&mut tx, &input.role_id, &target).await?;
        let existing:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.role_bindings WHERE subject_id=$1 AND role_id=$2 AND scope_type=$3 AND scope_id=$4 AND (expires_at IS NULL OR expires_at>public.ms_now()))")
            .bind(&actor.id).bind(&input.role_id).bind(target.kind()).bind(target.id()).fetch_one(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        if existing {
            return Err(Error::Conflict(
                "requested role already has a binding".into(),
            ));
        }
        // Expiring a pending request is not an authorization grant. The final
        // binding's deadline is enforced by the normal IAM read/publisher path.
        let expired:Vec<String>=sqlx::query_scalar("UPDATE platform_iam.staff_jit_requests SET status='expired' WHERE subject_id=$1 AND status='pending' AND request_expires_at<=$2 AND scope_type=$3 AND scope_id=$4 RETURNING id")
            .bind(&actor.id).bind(now).bind(target.kind()).bind(target.id()).fetch_all(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        for id in expired {
            audit(&mut tx, actor, &target, &id, "expired").await?;
        }
        let pending:i64=sqlx::query_scalar("SELECT count(*) FROM platform_iam.staff_jit_requests WHERE subject_id=$1 AND status='pending' AND request_expires_at>$2").bind(&actor.id).bind(now).fetch_one(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        if pending >= 5 {
            return Err(Error::Forbidden);
        }
        let credential:String=sqlx::query_scalar("SELECT credential_id FROM platform_iam.flare_staff_mfa_credentials WHERE user_id=$1 AND enabled_at IS NOT NULL").bind(&actor.id).fetch_one(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        let password_hash: String = sqlx::query_scalar(
            "SELECT password_hash FROM platform_iam.flare_iam_employees WHERE id=$1",
        )
        .bind(&actor.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| Error::Unavailable)?;
        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO platform_iam.staff_jit_requests(id,subject_id,scope_type,scope_id,role_id,role_snapshot,duration_minutes,reason,credential_id,created_at,request_expires_at,password_fingerprint) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)")
            .bind(&id).bind(&actor.id).bind(target.kind()).bind(target.id()).bind(&input.role_id).bind(snapshot).bind(i16::try_from(input.duration_minutes).map_err(|_|Error::Unavailable)?)
            .bind(input.reason.trim()).bind(credential).bind(now).bind(now.checked_add(REQUEST_LIFETIME_MS).ok_or(Error::Unavailable)?).bind(fingerprint(&password_hash)).execute(&mut *tx).await.map_err(|e|if e.as_database_error().is_some_and(|e|e.is_unique_violation()){Error::Conflict("a pending request already exists".into())}else{Error::Unavailable})?;
        audit(&mut tx, actor, &target, &id, "requested").await?;
        assurance(&mut tx, actor, sid).await?;
        let value = view(&mut tx, &id).await?;
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(value)
    }
    pub async fn list_jit(
        &self,
        actor: &Actor,
        sid: &str,
        review_scope: Option<BindingScope>,
    ) -> Result<Vec<Value>> {
        // A read: also runs on the SELECT-only query login, so no row locks.
        let mut tx = self.transaction().await?;
        super::mfa::check_interactive(&mut tx, &actor.id, actor.tenant_id.as_deref(), sid, false)
            .await?;
        let target = review_scope
            .as_ref()
            .cloned()
            .unwrap_or(scope(actor.tenant_id.as_deref())?);
        if review_scope.is_some() {
            staff_management::authorize(
                &mut tx,
                actor,
                &target,
                "admin:rbac:employees:assign_roles:manage",
            )
            .await?;
        }
        let rows=sqlx::query_scalar(&format!("SELECT {VIEW} FROM platform_iam.staff_jit_requests j WHERE j.scope_type=$1 AND j.scope_id=$2 AND ($3 OR j.subject_id=$4) ORDER BY j.created_at DESC,j.id DESC LIMIT 100"))
            .bind(target.kind()).bind(target.id()).bind(review_scope.is_some()).bind(&actor.id).fetch_all(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(rows)
    }
    pub async fn jit_options(&self, actor: &Actor, sid: &str) -> Result<Vec<Value>> {
        // A read: also runs on the SELECT-only query login, so no row locks.
        let mut tx = self.transaction().await?;
        super::mfa::check_interactive(&mut tx, &actor.id, actor.tenant_id.as_deref(), sid, false)
            .await?;
        let scope = scope(actor.tenant_id.as_deref())?;
        let rows=sqlx::query_scalar("SELECT jsonb_build_object('id',r.id,'code',r.code,'name',r.name) FROM platform_iam.flare_iam_roles r
          WHERE r.scope_type=$1 AND COALESCE(r.tenant_id,'')=$2 AND COALESCE(r.builtin_key,'') NOT IN ('platform_admin','tenant_owner')
          AND NOT EXISTS(SELECT 1 FROM platform_iam.role_bindings b WHERE b.role_id=r.id AND b.subject_id=$3 AND b.scope_type=$1 AND b.scope_id=$2 AND (b.expires_at IS NULL OR b.expires_at>public.ms_now()))
          ORDER BY r.code,r.id LIMIT 100")
            .bind(scope.kind()).bind(scope.id()).bind(&actor.id).fetch_all(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(rows)
    }
    pub async fn decide_jit(
        &self,
        actor: &Actor,
        sid: &str,
        target: &BindingScope,
        id: &str,
        input: JitDecision,
    ) -> Result<Value> {
        input.validate()?;
        let mut tx = self.transaction().await?;
        let mut fence = RoleBundleTransaction::lock(&mut tx).await?;
        let now = assurance(fence.transaction(), actor, sid).await?;
        let authority = staff_management::authorize(
            fence.transaction(),
            actor,
            target,
            "admin:rbac:employees:assign_roles:manage",
        )
        .await?;
        let row=sqlx::query("SELECT * FROM platform_iam.staff_jit_requests WHERE id=$1 AND scope_type=$2 AND scope_id=$3 FOR UPDATE")
            .bind(id).bind(target.kind()).bind(target.id()).fetch_optional(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?.ok_or(Error::NotFound)?;
        let subject: String = row.get("subject_id");
        if subject == actor.id {
            return Err(Error::Forbidden);
        }
        if row.get::<String, _>("status") != "pending"
            || row.get::<i64, _>("request_expires_at") <= now
        {
            return Err(Error::Conflict("JIT request is no longer pending".into()));
        }
        let mut expiry = None;
        if input.approve {
            let password:Option<String>=sqlx::query_scalar("SELECT e.password_hash FROM platform_iam.flare_staff_mfa_credentials c JOIN platform_iam.flare_iam_employees e ON e.id=c.user_id WHERE c.user_id=$1 AND c.credential_id=$2 AND c.enabled_at IS NOT NULL AND e.is_active AND e.tenant_id IS NOT DISTINCT FROM NULLIF($3,'') AND COALESCE(e.attrs->'must_change_password','false'::jsonb)='false'::jsonb")
                .bind(&subject).bind(row.get::<String,_>("credential_id")).bind(target.id()).fetch_optional(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?;
            use subtle::ConstantTimeEq;
            if !password.is_some_and(|hash| {
                bool::from(
                    fingerprint(&hash)
                        .as_bytes()
                        .ct_eq(row.get::<String, _>("password_fingerprint").as_bytes()),
                )
            }) {
                return Err(Error::Forbidden);
            }
            let role: String = row.get("role_id");
            if role_snapshot(fence.transaction(), &role, target).await?
                != row.get::<Value, _>("role_snapshot")
            {
                return Err(Error::Conflict(
                    "requested role changed; submit a new request".into(),
                ));
            }
            let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_iam.role_bindings WHERE subject_id=$1 AND role_id=$2 AND scope_type=$3 AND scope_id=$4 AND (expires_at IS NULL OR expires_at>public.ms_now()))")
                .bind(&subject).bind(&role).bind(target.kind()).bind(target.id()).fetch_one(&mut **fence.transaction()).await.map_err(|_|Error::Unavailable)?;
            if exists {
                return Err(Error::Conflict(
                    "binding changed while request was pending".into(),
                ));
            }
            let intent = JitElevation {
                role_id: role.clone(),
                duration_minutes: u16::try_from(row.get::<i16, _>("duration_minutes"))
                    .map_err(|_| Error::Unavailable)?,
                reason: row.get("reason"),
            };
            let deadline = intent.binding_deadline(now, authority.earliest_expiry_ms)?;
            if !role_bindings::grant(
                &mut fence,
                &self.host,
                actor,
                target,
                &subject,
                &role,
                Some(deadline),
            )
            .await?
            {
                return Err(Error::Conflict("JIT binding not created".into()));
            }
            expiry = Some(deadline);
            fence.prepare(&self.host, &self.keys, false).await?;
        }
        sqlx::query("UPDATE platform_iam.staff_jit_requests SET status=$2,decided_by=$3,decided_at=$4,decision_reason=$5,binding_expires_at=$6 WHERE id=$1")
            .bind(id).bind(if input.approve{"approved"}else{"rejected"}).bind(&actor.id).bind(now).bind(input.reason.trim()).bind(expiry).execute(&mut *tx).await.map_err(|_|Error::Unavailable)?;
        audit(
            &mut tx,
            actor,
            target,
            id,
            if input.approve {
                "approved"
            } else {
                "rejected"
            },
        )
        .await?;
        assurance(&mut tx, actor, sid).await?;
        still_valid(&mut tx, row.get("request_expires_at")).await?;
        let value = view(&mut tx, id).await?;
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(value)
    }
    pub async fn cancel_jit(&self, actor: &Actor, sid: &str, id: &str) -> Result<()> {
        let mut tx = self.transaction().await?;
        RoleBundleTransaction::lock(&mut tx).await?;
        assurance(&mut tx, actor, sid).await?;
        let target = scope(actor.tenant_id.as_deref())?;
        let changed=sqlx::query("UPDATE platform_iam.staff_jit_requests SET status='cancelled' WHERE id=$1 AND subject_id=$2 AND scope_type=$3 AND scope_id=$4 AND status='pending' AND request_expires_at>public.ms_now()")
            .bind(id).bind(&actor.id).bind(target.kind()).bind(target.id()).execute(&mut *tx).await.map_err(|_|Error::Unavailable)?.rows_affected();
        if changed != 1 {
            return Err(Error::Conflict("JIT request cannot be cancelled".into()));
        }
        audit(&mut tx, actor, &target, id, "cancelled").await?;
        tx.commit().await.map_err(|_| Error::Unavailable)
    }
}
