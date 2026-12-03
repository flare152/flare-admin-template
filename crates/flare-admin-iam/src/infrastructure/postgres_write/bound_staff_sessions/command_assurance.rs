//! Command assurance: sealed facts from a live interactive session with an enabled, fresh MFA
//! credential, issued for one command and rechecked inside the host's own transaction, so the
//! command commits only while that session and credential still hold.
//!
//! The host owns `command_id` and must refuse a command id it has already executed: an
//! assurance proves who asked and how freshly, not that the command is new.
use super::*;
use flare_admin_kernel::InTx;

/// Never deserializable from a header, cookie claim or caller JSON.
pub struct CommandAssurance {
    subject: String,
    tenant: Option<String>,
    sid: String,
    command_id: String,
    credential_id: String,
    credential_revision: String,
    verified_at_ms: i64,
    now_ms: i64,
}
enum Stage<'a> {
    Issue,
    Recheck(&'a CommandAssurance),
}
impl CommandAssurance {
    /// The enabled MFA credential the assurance was issued on. For the host's command
    /// re-authentication claim (the IM console signs it).
    pub fn credential_id(&self) -> &str {
        &self.credential_id
    }
    /// The database clock when the assurance was issued. For the host's command
    /// re-authentication claim (the IM console signs it).
    pub fn now_ms(&self) -> i64 {
        self.now_ms
    }
    /// The enabled credential's revision (its enablement time) the assurance was issued on.
    pub fn credential_revision(&self) -> &str {
        &self.credential_revision
    }
    /// When the session last verified MFA.
    pub fn verified_at_ms(&self) -> i64 {
        self.verified_at_ms
    }
}
impl BoundStaffSessions {
    pub async fn command_assurance(
        &self,
        subject: &str,
        tenant: Option<&str>,
        sid: &str,
        command_id: &str,
    ) -> Result<CommandAssurance> {
        let mut tx = self.transaction().await?;
        let facts = assure(&mut tx, subject, tenant, sid, command_id, Stage::Issue).await?;
        // No facts are released after an unknown COMMIT or a failed audit.
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(facts)
    }
    /// Recheck the same interactive family and credential inside the host's transaction, right
    /// before it acts. The session and credential rows stay locked (`FOR UPDATE`), and the
    /// audit evidence stays uncommitted, until the host commits or rolls back: an MFA reset,
    /// revocation or re-enrolment waits for the command instead of racing it. The host bounds
    /// its own transaction; IAM does not change its settings.
    pub async fn recheck_command_assurance_in(
        &self,
        tx: &mut InTx<'_>,
        subject: &str,
        tenant: Option<&str>,
        sid: &str,
        command_id: &str,
        expected: &CommandAssurance,
    ) -> Result<CommandAssurance> {
        // A savepoint released into the host's transaction: the locks and evidence stay
        // there until the host commits; a refused recheck rolls back only its own work.
        let mut tx = sqlx::Connection::begin(tx.connection())
            .await
            .map_err(|_| Error::Unavailable)?;
        let facts = assure(
            &mut tx,
            subject,
            tenant,
            sid,
            command_id,
            Stage::Recheck(expected),
        )
        .await?;
        tx.commit().await.map_err(|_| Error::Unavailable)?;
        Ok(facts)
    }
}

/// Locks and reads the interactive session and its enabled MFA credential, checks freshness
/// (and, on recheck, that nothing changed since issue), and records the audit effect in `tx`.
async fn assure(
    tx: &mut Transaction<'_, Postgres>,
    subject: &str,
    tenant: Option<&str>,
    sid: &str,
    command_id: &str,
    stage: Stage<'_>,
) -> Result<CommandAssurance> {
    if command_id.is_empty() || command_id.len() > 128 || command_id.chars().any(char::is_control) {
        return Err(Error::Forbidden);
    }
    RoleBundleTransaction::lock(tx).await?;
    let (now, _) = super::mfa::lock_interactive(tx, subject, tenant, sid, false).await?;
    if !super::mfa::enabled_in_tx(tx, subject).await? {
        return Err(Error::Forbidden);
    }
    super::mfa::require_fresh_in_tx(tx, subject, tenant, sid).await?;
    let row = sqlx::query("SELECT c.credential_id,c.enabled_at,s.mfa_verified_at
            FROM platform_iam.flare_staff_mfa_credentials c JOIN platform_iam.flare_auth_refresh_sessions s
            ON s.user_id=c.user_id AND s.mfa_credential_id=c.credential_id
            WHERE c.user_id=$1 AND s.sid=$2 AND c.enabled_at IS NOT NULL
            AND s.scope_tenant_id IS NOT DISTINCT FROM $3 AND s.revoked_at IS NULL FOR UPDATE OF c,s")
            .bind(subject).bind(sid).bind(tenant).fetch_optional(&mut **tx).await
            .map_err(|_| Error::Unavailable)?.ok_or(Error::Forbidden)?;
    let enabled: i64 = row.get("enabled_at");
    let verified: i64 = row.get("mfa_verified_at");
    if enabled <= 0
        || verified < enabled
        || verified > now
        || now.saturating_sub(verified) >= crate::domain::aggregate::mfa::MFA_FRESHNESS_MS
    {
        return Err(Error::Forbidden);
    }
    let facts = CommandAssurance {
        subject: subject.into(),
        tenant: tenant.map(str::to_owned),
        sid: sid.into(),
        command_id: command_id.into(),
        credential_id: row.get("credential_id"),
        credential_revision: enabled.to_string(),
        verified_at_ms: verified,
        now_ms: now,
    };
    let action = match stage {
        Stage::Issue => "issue",
        Stage::Recheck(expected) => {
            if facts.subject != expected.subject
                || facts.tenant != expected.tenant
                || facts.sid != expected.sid
                || facts.command_id != expected.command_id
                || facts.credential_id != expected.credential_id
                || facts.credential_revision != expected.credential_revision
                || facts.verified_at_ms < expected.verified_at_ms
                || facts.now_ms < expected.now_ms
            {
                return Err(Error::Forbidden);
            }
            "recheck"
        }
    };
    flare_admin_audit::api::transaction::staff_command_assurance_effect(
        tx, subject, tenant, command_id, action,
    )
    .await?;
    Ok(facts)
}
