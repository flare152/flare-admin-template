pub mod crypto;
pub mod login_domains;
pub mod rbac;
pub mod staff_sessions;
use crate::domain::aggregate::staff_preferences::StaffPreferences;
use crate::domain::ports::CaptchaProvider;
use crate::domain::read_repo::IdentityReadModel;
use crate::domain::write_repo::IdentityRepository;
use crate::domain::{Actor, Login, Profile};
use flare_admin_kernel::Result;
use flare_admin_kernel::{
    Error,
    fault::{Fault, FaultKind},
};
use sha2::{Digest, Sha256};
use std::time::Duration;

fn login_attempt_key(scope: &str, username: &str, client_ip: &str) -> String {
    // Length-prefixed fields prevent IPv6/username delimiter collisions. The DB
    // counter key must not retain account names or client addresses in cleartext.
    let username = username.trim().to_lowercase();
    let mut digest = Sha256::new();
    for field in [scope, client_ip, username.as_str()] {
        digest.update((field.len() as u32).to_be_bytes());
        digest.update(field.as_bytes());
    }
    format!("login:{:x}", digest.finalize())
}

fn login_backoff(attempts: i32) -> Duration {
    if attempts <= 2 {
        Duration::ZERO
    } else {
        Duration::from_millis((100_u64 << (attempts - 3).min(5)).min(2_000))
    }
}
pub struct CommandHandler<R, Q, C> {
    pub repository: R,
    pub read: Q,
    pub captcha: C,
}
impl<R: IdentityRepository, Q: IdentityReadModel, C: CaptchaProvider> CommandHandler<R, Q, C> {
    /// Throttle, captcha and password verification for the cookie staff session. Returns the
    /// throttle key, which the caller clears in the same transaction that persists its session.
    pub async fn verify_credentials(
        &self,
        mut input: Login,
        policy: crate::domain::LoginPolicy,
        client_ip: &str,
    ) -> Result<(String, Actor)> {
        input.validate()?;
        input.tenant_code = policy.tenant_code.clone();
        let key = login_attempt_key(policy.scope(), &input.username, client_ip);
        let attempts = self.repository.attempt(&key).await?;
        if attempts > 10 {
            return Err(Error::RateLimited);
        }
        tokio::time::sleep(login_backoff(attempts)).await;
        if policy.captcha_enabled {
            self.captcha.verify(input.captcha_token.as_deref()).await?;
        }
        let actor = self
            .read
            .credentials(&input)
            .await
            .map_err(|error| match error {
                Error::Unauthorized => {
                    Fault::new(FaultKind::Authentication, "error.auth.failed").into()
                }
                other => other,
            })?;
        if actor.tenant_id != policy.tenant_id
            && !(policy.allow_platform && actor.tenant_id.is_none())
        {
            return Err(Fault::new(FaultKind::Authentication, "error.auth.failed").into());
        }
        Ok((key, actor))
    }
    pub async fn update_profile(&self, actor: &Actor, input: Profile) -> Result<()> {
        input.validate()?;
        self.repository.update_profile(actor, input).await
    }
    pub async fn save_preferences(
        &self,
        actor: &Actor,
        input: StaffPreferences,
    ) -> Result<StaffPreferences> {
        input.validate()?;
        self.repository.save_preferences(actor, &input).await?;
        Ok(input)
    }
}

#[cfg(test)]
mod login_throttle_tests {
    use super::*;

    #[test]
    fn key_is_scoped_to_ip_tenant_and_account() {
        let base = login_attempt_key("tenant-a", "Admin", "192.0.2.1");
        assert_eq!(base, login_attempt_key("tenant-a", "admin", "192.0.2.1"));
        assert_ne!(base, login_attempt_key("tenant-a", "admin", "192.0.2.2"));
        assert_ne!(base, login_attempt_key("tenant-b", "admin", "192.0.2.1"));
        assert_ne!(base, login_attempt_key("tenant-a", "other", "192.0.2.1"));
        assert_ne!(
            login_attempt_key("tenant-a", "abcd:admin", "2001:db8::1"),
            login_attempt_key("tenant-a", "admin", "2001:db8::1:abcd")
        );
        assert!(!base.contains("admin"));
        assert!(!base.contains("192.0.2.1"));
    }

    #[test]
    fn delay_grows_then_caps() {
        assert_eq!(login_backoff(1), Duration::ZERO);
        assert_eq!(login_backoff(2), Duration::ZERO);
        assert_eq!(login_backoff(3), Duration::from_millis(100));
        assert_eq!(login_backoff(6), Duration::from_millis(800));
        assert_eq!(login_backoff(10), Duration::from_millis(2_000));
    }
}

#[cfg(test)]
mod human_verification_tests {
    use super::*;
    use async_trait::async_trait;
    use serde_json::Value;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    struct Repository;
    #[async_trait]
    impl IdentityRepository for Repository {
        async fn attempt(&self, _: &str) -> Result<i32> {
            Ok(1)
        }
        async fn update_profile(&self, _: &Actor, _: Profile) -> Result<()> {
            unreachable!()
        }
        async fn save_preferences(&self, _: &Actor, _: &StaffPreferences) -> Result<()> {
            unreachable!()
        }
    }

    struct Read(Arc<AtomicUsize>);
    #[async_trait]
    impl IdentityReadModel for Read {
        async fn credentials(&self, _: &Login) -> Result<Actor> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(Actor {
                id: "staff".into(),
                name: "admin".into(),
                tenant_id: Some("123".into()),
                role: "admin".into(),
                must_change_password: false,
            })
        }
        async fn profile(&self, _: &Actor) -> Result<Value> {
            unreachable!()
        }
    }

    struct Unavailable(Arc<AtomicUsize>);
    #[async_trait]
    impl CaptchaProvider for Unavailable {
        async fn verify(&self, _: Option<&str>) -> Result<()> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(Error::Unavailable)
        }
    }

    #[tokio::test]
    async fn enabled_verification_outage_blocks_password_check_and_disabled_skips_provider() {
        let credential_reads = Arc::new(AtomicUsize::new(0));
        let cap_calls = Arc::new(AtomicUsize::new(0));
        let handler = CommandHandler {
            repository: Repository,
            read: Read(credential_reads.clone()),
            captcha: Unavailable(cap_calls.clone()),
        };
        for enabled in [true, false] {
            let result = handler
                .verify_credentials(
                    Login {
                        username: "admin".into(),
                        password: "secret".into(),
                        tenant_code: None,
                        captcha_token: Some("console:proof:token".into()),
                    },
                    crate::domain::LoginPolicy {
                        allow_platform: false,
                        tenant_id: Some("123".into()),
                        tenant_code: Some("tenant".into()),
                        captcha_enabled: enabled,
                    },
                    "127.0.0.1",
                )
                .await;
            if enabled {
                assert!(matches!(result, Err(Error::Unavailable)));
                assert_eq!(credential_reads.load(Ordering::SeqCst), 0);
            } else {
                assert!(result.is_ok());
                assert_eq!(credential_reads.load(Ordering::SeqCst), 1);
            }
        }
        assert_eq!(cap_calls.load(Ordering::SeqCst), 1);
    }
}
