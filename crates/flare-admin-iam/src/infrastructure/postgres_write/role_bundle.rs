//! IAM-owned staff RoleBundle compilation, state and transactional publication.
//! Catalog owns allocation/outbox persistence through the consumer-owned infrastructure
//! seam below; IAM never imports Catalog. The derived bundle does not grant by itself.
use flare_admin_kernel::persistence::map_error;
use flare_admin_kernel::{Error, InTx, Result};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};

/// IAM-defined infrastructure port for the Catalog-owned version clock and outbox.
///
/// The caller owns this exact SQLx transaction. Implementations may not acquire another pool
/// connection, begin/commit/rollback, dispatch network effects or reorder the Catalog lock.
/// The two operations preserve allocation -> wire serialization -> outbox/watermark sequencing.
/// This storage seam belongs to infrastructure; pure domain/application APIs do not expose SQLx.
#[async_trait::async_trait]
pub trait ProjectionOutbox: Send + Sync {
    async fn next_version(&self, tx: &mut InTx<'_>) -> Result<i64>;

    /// Persist a platform-wide IM Server RoleBundle intent and its desired-version watermark.
    /// Routing is fixed by the Catalog adapter, never provided by IAM or an HTTP caller.
    async fn insert_role_bundle(
        &self,
        tx: &mut InTx<'_>,
        version: i64,
        payload: &Value,
    ) -> Result<()>;
}

/// Live access-token revocations the bundle may carry; mirrors the IM Server receiver's bound.
pub const MAX_REVOKED_SESSION_JTI: i64 = 4096;
/// Receiver bounds; refuse before allocating/persisting an unusable intent.
pub const MAX_ROLE_GRANTS: usize = 4096;
pub use crate::domain::aggregate::rbac::permission_catalog::MAX_PERMISSIONS_PER_ROLE;
/// Transaction-scoped advisory lock ("FLARERB1") serializing compile + publish.
const ROLE_BUNDLE_PUBLISH_LOCK: i64 = 0x464c_4152_4552_4231;

/// Staff-session verification keys the bundle distributes (JWKS). Empty when no IAM signing key
/// is configured; the gateway then cannot verify any staff session and fails closed.
#[derive(Clone, Debug)]
pub struct IamKeys {
    pub jwks: Value,
}
impl IamKeys {
    pub fn none() -> Self {
        Self {
            jwks: json!({"keys": []}),
        }
    }
    pub fn ed25519(kid: &str, public_key: &[u8; 32]) -> Self {
        Self {
            jwks: json!({"keys": [{
                "kty": "OKP", "crv": "Ed25519", "alg": "EdDSA", "use": "sig",
                "kid": kid, "x": base64url(public_key),
            }]}),
        }
    }
}

pub fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[n as usize & 63] as char);
        }
    }
    out
}

/// One role's effective grants at one scope, as the role-change event carries it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct RoleGrant {
    pub role_id: String,
    pub scope_type: String,
    pub scope_id: String,
    pub code: String,
    pub permissions: Vec<String>,
}

/// Compiled bundle content without the version; hashed to decide whether a publish is needed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bundle {
    pub roles: Vec<RoleGrant>,
    pub revoked_session_jti: Vec<String>,
    pub jwks: Value,
}
impl Bundle {
    fn validate_limits(&self) -> Result<()> {
        if self.roles.len() > MAX_ROLE_GRANTS
            || self
                .roles
                .iter()
                .any(|role| role.permissions.len() > MAX_PERMISSIONS_PER_ROLE)
        {
            return Err(Error::bad("RoleBundle exceeds receiver limits"));
        }
        if self.roles.len() * 10 >= MAX_ROLE_GRANTS * 7 {
            tracing::warn!(
                roles = self.roles.len(),
                limit = MAX_ROLE_GRANTS,
                "RoleBundle approaching receiver role limit"
            );
        }
        Ok(())
    }
    pub fn content_hash(&self) -> String {
        use sha2::{Digest, Sha256};
        let canonical = json!({
            "roles": self.roles.iter().map(|r| json!({
                "role_id": r.role_id, "scope_type": r.scope_type, "scope_id": r.scope_id,
                "code": r.code, "permissions": r.permissions,
            })).collect::<Vec<_>>(),
            "revoked": self.revoked_session_jti,
            "jwks": self.jwks,
        });
        format!("{:x}", Sha256::digest(canonical.to_string().as_bytes()))
    }
    /// The role-change event payload: the host's outbox stores it and its consumers, if any,
    /// project it; IAM never names a receiver.
    pub fn event(&self, version: i64) -> Value {
        json!({
            "version": version,
            "roles": self.roles,
            "revoked_session_jti": self.revoked_session_jti,
            "jwks": self.jwks,
        })
    }
}

/// The single normal compiler: real, active role bindings and bounded revocations.
pub async fn compile(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    keys: &IamKeys,
) -> Result<Bundle> {
    crate::infrastructure::postgres_write::rbac::pg::role_bindings::compile_bundle(tx, keys).await
}

/// Borrowed mutation fence. Acquire BEFORE IAM writes and before Catalog's
/// version-clock lock. The caller still owns commit/rollback and cancellation.
/// All writers must use the same lock: a publisher cannot retroactively
/// serialize writes made before it acquired the lock.
pub struct RoleBundleTransaction<'borrow, 'connection> {
    tx: &'borrow mut sqlx::Transaction<'connection, sqlx::Postgres>,
    bindings_changed: bool,
}

/// An outbox intent, NOT a commit acknowledgement or a receiver acknowledgement.
#[derive(Debug)]
pub struct PreparedPublication {
    version: i64,
    roles: usize,
    revoked: usize,
    changed: bool,
}
impl PreparedPublication {
    pub fn version(&self) -> i64 {
        self.version
    }
    pub fn roles(&self) -> usize {
        self.roles
    }
    pub fn revoked(&self) -> usize {
        self.revoked
    }
    pub fn changed(&self) -> bool {
        self.changed
    }
}

impl<'borrow, 'connection> RoleBundleTransaction<'borrow, 'connection> {
    pub async fn lock(
        tx: &'borrow mut sqlx::Transaction<'connection, sqlx::Postgres>,
    ) -> Result<Self> {
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(ROLE_BUNDLE_PUBLISH_LOCK)
            .execute(&mut **tx)
            .await
            .map_err(map_error)?;
        Ok(Self {
            tx,
            bindings_changed: false,
        })
    }

    pub fn transaction(&mut self) -> &mut sqlx::Transaction<'connection, sqlx::Postgres> {
        self.tx
    }
    pub(crate) fn binding_changed(&mut self) {
        self.bindings_changed = true;
    }

    /// State + version + outbox in the exact borrowed UOW. No pool acquisition,
    /// transaction boundary, network dispatch or published-success log.
    /// On error the caller must abort the WHOLE UOW, never commit partial writes.
    /// An unchanged bundle leaves caller business writes intact (no rollback).
    pub async fn prepare(
        self,
        keys: &IamKeys,
        outbox: &dyn ProjectionOutbox,
        force: bool,
    ) -> Result<PreparedPublication> {
        let bundle = compile(self.tx, keys).await?;
        prepare_locked(self.tx, bundle, outbox, force || self.bindings_changed).await
    }

    /// Target-model path, activated only with the coordinated R4-3c schema and
    /// writer/session cutover. No absent-table fallback to synthetic identities.
    pub async fn prepare_persisted(
        self,
        keys: &IamKeys,
        outbox: &dyn ProjectionOutbox,
        force: bool,
    ) -> Result<PreparedPublication> {
        let bundle =
            crate::infrastructure::postgres_write::rbac::pg::role_bindings::compile_bundle(
                self.tx, keys,
            )
            .await?;
        prepare_locked(self.tx, bundle, outbox, force || self.bindings_changed).await
    }
}

async fn prepare_locked(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    bundle: Bundle,
    outbox: &dyn ProjectionOutbox,
    force: bool,
) -> Result<PreparedPublication> {
    bundle.validate_limits()?;
    let hash = bundle.content_hash();
    let state = sqlx::query(
        "SELECT content_hash, version FROM platform_iam.flare_role_bundle_state WHERE singleton = 1 FOR UPDATE",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_error)?;
    let previous = state.as_ref().map(|row| {
        (
            row.get::<String, _>("content_hash"),
            row.get::<i64, _>("version"),
        )
    });
    if !force && previous.as_ref().is_some_and(|(h, _)| *h == hash) {
        let version = previous.map(|(_, v)| v).unwrap_or(0);
        return Ok(PreparedPublication {
            version,
            roles: bundle.roles.len(),
            revoked: bundle.revoked_session_jti.len(),
            changed: false,
        });
    }
    let mut port = InTx::of(tx);
    let version = outbox.next_version(&mut port).await?;
    let payload = bundle.event(version);
    outbox
        .insert_role_bundle(&mut port, version, &payload)
        .await?;
    sqlx::query(
        "INSERT INTO platform_iam.flare_role_bundle_state(singleton,content_hash,version,published_at) VALUES(1,$1,$2,ms_now()) \
         ON CONFLICT(singleton) DO UPDATE SET content_hash=EXCLUDED.content_hash,version=EXCLUDED.version,published_at=ms_now()",
    )
    .bind(&hash)
    .bind(version)
    .execute(&mut **tx)
    .await
    .map_err(map_error)?;
    Ok(PreparedPublication {
        version,
        roles: bundle.roles.len(),
        revoked: bundle.revoked_session_jti.len(),
        changed: true,
    })
}

/// Standalone reconciliation wrapper. Business UOWs use RoleBundleTransaction.
pub async fn publish(
    pool: &PgPool,
    keys: &IamKeys,
    outbox: &dyn ProjectionOutbox,
    force: bool,
) -> Result<Value> {
    let mut tx = pool.begin().await.map_err(map_error)?;
    let prepared = RoleBundleTransaction::lock(&mut tx)
        .await?
        .prepare_persisted(keys, outbox, force)
        .await?;
    if !prepared.changed {
        tx.rollback().await.map_err(map_error)?;
        return Ok(json!({"status":"unchanged","version":prepared.version,"roles":prepared.roles}));
    }
    tx.commit().await.map_err(map_error)?;
    tracing::info!(
        target: "flare_admin::infrastructure::role_bundle",
        version = prepared.version,
        roles = prepared.roles,
        revoked = prepared.revoked,
        forced = force,
        "role bundle published"
    );
    Ok(
        json!({"status":"published","version":prepared.version,"roles":prepared.roles,"revoked":prepared.revoked}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_and_permission_caps_refuse_overflow_not_truncate() {
        let role = RoleGrant {
            role_id: "1".into(),
            scope_type: "platform".into(),
            scope_id: String::new(),
            code: "admin".into(),
            permissions: vec!["read".into(); MAX_PERMISSIONS_PER_ROLE],
        };
        let mut bundle = Bundle {
            roles: vec![role.clone(); MAX_ROLE_GRANTS],
            revoked_session_jti: vec![],
            jwks: IamKeys::none().jwks,
        };
        assert!(bundle.validate_limits().is_ok());
        bundle.roles.push(role);
        assert!(bundle.validate_limits().is_err());
        bundle.roles.truncate(1);
        bundle.roles[0].permissions.push("overflow".into());
        assert!(bundle.validate_limits().is_err());
    }

    #[test]
    fn base64url_matches_rfc4648_without_padding() {
        assert_eq!(base64url(b""), "");
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(b"foo"), "Zm9v");
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn event_never_derives_navigation_ancestors_from_an_exact_grant() {
        let bundle = Bundle {
            roles: vec![RoleGrant {
                role_id: "10001".into(),
                scope_type: "tenant".into(),
                scope_id: "17".into(),
                code: "custom".into(),
                permissions: vec!["im:users:freeze".into()],
            }],
            revoked_session_jti: vec![],
            jwks: IamKeys::none().jwks,
        };
        assert_eq!(
            bundle.event(1)["roles"][0]["permissions"],
            json!(["im:users:freeze"])
        );
    }

    #[test]
    fn content_hash_ignores_version_and_tracks_content() {
        let bundle = Bundle {
            roles: vec![RoleGrant {
                role_id: "10001".into(),
                scope_type: "platform".into(),
                scope_id: String::new(),
                code: "super_admin".into(),
                permissions: vec!["im".into()],
            }],
            revoked_session_jti: vec![],
            jwks: IamKeys::none().jwks,
        };
        let hash = bundle.content_hash();
        assert_eq!(hash.len(), 64);
        assert_eq!(bundle.event(1)["version"], json!(1));
        assert_eq!(bundle.event(2)["roles"], bundle.event(1)["roles"]);
        let mut changed = bundle.clone();
        changed.revoked_session_jti.push("jti-1".into());
        assert_ne!(changed.content_hash(), hash);
        assert_eq!(
            IamKeys::ed25519("iam-1", &[7; 32]).jwks["keys"][0]["kid"],
            json!("iam-1")
        );
    }
}
