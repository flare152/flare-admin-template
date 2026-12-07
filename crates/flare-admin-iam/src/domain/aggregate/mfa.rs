//! Staff TOTP domain decisions only: no HTTP, session, database, or trusted-clock adapter.
//!
//! A verification intent is not durable consumption. The future IAM Owner must lock the
//! credential's state across every family/replica, use authoritative server time, recheck
//! employee/tenant/credential validity, persist failure or success state, and commit
//! before issuing freshness or completing login. Replanning one snapshot can produce two
//! accepted intents; this module neither chooses a persistence winner nor revokes sessions.

use hmac::{Hmac, Mac};
use rand_core::{OsRng, RngCore};
use sha1::Sha1;
use sha2::Sha256;
use subtle::{Choice, ConstantTimeEq};
use zeroize::{Zeroize, Zeroizing};

pub const TOTP_PERIOD_MS: i64 = 30_000;
pub const TOTP_SEED_BYTES: usize = 32;
pub const MFA_FAILURE_LIMIT: u8 = 5;
pub const MFA_COOLDOWN_MS: i64 = 5 * 60 * 1_000;
pub const MFA_FRESHNESS_MS: i64 = 5 * 60 * 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MfaError {
    #[error("MFA timestamp must be nonnegative UTC milliseconds")]
    InvalidTimestamp,
    #[error("MFA clock moved backwards")]
    ClockRollback,
    #[error("MFA timestamp overflow")]
    TimeOverflow,
    #[error("MFA persisted state is invalid")]
    InvalidState,
    #[error("MFA OTP must contain exactly six ASCII digits")]
    InvalidCode,
    #[error("MFA secret generation failed")]
    EntropyUnavailable,
    #[error("MFA secret is invalid")]
    InvalidSecret,
    #[error("MFA enrollment label is invalid")]
    InvalidLabel,
    #[error("MFA authenticator is not supported")]
    InvalidAuthenticator,
    #[error("MFA binding is invalid")]
    InvalidBinding,
    #[error("MFA binding does not match")]
    BindingMismatch,
    #[error("MFA verification is in the future")]
    FutureVerification,
    #[error("MFA freshness expired")]
    FreshnessExpired,
}

/// The app an employee binds. Google and Microsoft Authenticator ignore the URI's algorithm and
/// compute SHA-1 codes; Flare 动态码 reads it, so it keeps SHA-256.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authenticator {
    Google,
    Microsoft,
    Flare,
}

impl Authenticator {
    pub fn parse(value: &str) -> Result<Self, MfaError> {
        match value {
            "google" => Ok(Self::Google),
            "microsoft" => Ok(Self::Microsoft),
            "flare" => Ok(Self::Flare),
            _ => Err(MfaError::InvalidAuthenticator),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Microsoft => "microsoft",
            Self::Flare => "flare",
        }
    }

    fn sha1(self) -> bool {
        !matches!(self, Self::Flare)
    }
}

/// Owned seed storage; deliberately has no Debug, Clone, Copy, or serde implementation.
/// Zeroizing clears owned seed storage on drop, not every compiler/HMAC stack copy.
///
/// ```compile_fail
/// use flare_admin_iam::domain::aggregate::mfa::TotpSecret;
/// fn log_secret(secret: &TotpSecret) { let _ = format!("{secret:?}"); }
/// ```
/// ```compile_fail
/// use flare_admin_iam::domain::aggregate::mfa::TotpSecret;
/// fn copy_secret(secret: &TotpSecret) -> TotpSecret { secret.clone() }
/// ```
/// ```compile_fail
/// use flare_admin_iam::domain::aggregate::mfa::TotpSecret;
/// fn serialize_secret(secret: &TotpSecret) { let _ = serde_json::to_string(secret); }
/// ```
pub struct TotpSecret {
    bytes: Zeroizing<[u8; TOTP_SEED_BYTES]>,
    authenticator: Authenticator,
}

/// Enrollment output is secret-bearing too: never Debug/serialize/log/cache it.
///
/// ```compile_fail
/// use flare_admin_iam::domain::aggregate::mfa::ProvisioningUri;
/// fn log_uri(uri: &ProvisioningUri) { let _ = format!("{uri:?}"); }
/// ```
/// ```compile_fail
/// use flare_admin_iam::domain::aggregate::mfa::ProvisioningUri;
/// fn copy_uri(uri: &ProvisioningUri) -> ProvisioningUri { uri.clone() }
/// ```
/// ```compile_fail
/// use flare_admin_iam::domain::aggregate::mfa::ProvisioningUri;
/// fn serialize_uri(uri: &ProvisioningUri) { let _ = serde_json::to_string(uri); }
/// ```
pub struct ProvisioningUri {
    value: Zeroizing<String>,
}

impl ProvisioningUri {
    /// Consume the output after one explicit delivery. A transport must not log the borrow
    /// or retain a copy; this does not provide network acknowledgement or enforce that rule.
    pub fn expose_once<T>(self, deliver: impl FnOnce(&str) -> T) -> T {
        deliver(self.value.as_str())
    }
}

impl TotpSecret {
    pub fn generate(authenticator: Authenticator) -> Result<Self, MfaError> {
        let mut bytes = Zeroizing::new([0_u8; TOTP_SEED_BYTES]);
        OsRng
            .try_fill_bytes(bytes.as_mut())
            .map_err(|_| MfaError::EntropyUnavailable)?;
        Ok(Self {
            bytes,
            authenticator,
        })
    }

    /// The future encrypted-storage adapter must supply an owned zeroizing plaintext.
    /// This is neither an encryption operation nor an enrollment/enable acknowledgement.
    pub fn from_bytes(
        bytes: Zeroizing<[u8; TOTP_SEED_BYTES]>,
        authenticator: Authenticator,
    ) -> Self {
        Self {
            bytes,
            authenticator,
        }
    }

    pub fn authenticator(&self) -> Authenticator {
        self.authenticator
    }

    /// Crate-private storage adapter boundary; never a wire serialization path.
    pub(crate) fn with_seed<T>(&self, encrypt: impl FnOnce(&[u8; 32]) -> T) -> T {
        encrypt(&self.bytes)
    }

    pub fn provisioning_uri(
        &self,
        issuer: &str,
        account_name: &str,
    ) -> Result<ProvisioningUri, MfaError> {
        if !valid_label(issuer) || !valid_label(account_name) {
            return Err(MfaError::InvalidLabel);
        }
        let encoded = Zeroizing::new(base32::encode(
            base32::Alphabet::RFC4648 { padding: false },
            self.bytes.as_ref(),
        ));
        let issuer = percent_encode(issuer);
        let account = percent_encode(account_name);
        let algorithm = if self.authenticator.sha1() {
            "SHA1"
        } else {
            "SHA256"
        };
        Ok(ProvisioningUri {
            value: Zeroizing::new(format!(
                "otpauth://totp/{issuer}:{account}?secret={}&issuer={issuer}&algorithm={algorithm}&digits=6&period=30",
                encoded.as_str()
            )),
        })
    }

    /// RFC 6238 with the authenticator's hash, six digits, fixed +/- one 30-second step. All three
    /// candidate codes are compared without early return. A collision chooses the
    /// highest acceptable counter. A match must be strictly newer than the stored
    /// last accepted step, and cannot also match any sealed (<= last) counter in
    /// the current window. This closes moving-window collisions without storing
    /// plaintext OTPs or permanently blacklisting naturally recurring six digits.
    pub fn verify(
        &self,
        code: &str,
        server_now_ms: i64,
        last_accepted_step: Option<u64>,
    ) -> Result<Option<u64>, MfaError> {
        let current = time_step(server_now_ms)?;
        if code.len() != 6 || !code.as_bytes().iter().all(u8::is_ascii_digit) {
            return Err(MfaError::InvalidCode);
        }
        let mut accepted = None;
        let mut replayed = Choice::from(0);
        for candidate in [
            current.checked_sub(1),
            Some(current),
            current.checked_add(1),
        ] {
            // At the epoch, still compare three times without accepting a nonexistent -1.
            let step = candidate.unwrap_or(current);
            let generated = self.code_at_step(step)?;
            let equal = generated[..].ct_eq(code.as_bytes());
            let sealed = candidate.is_some() && last_accepted_step.is_some_and(|last| step <= last);
            replayed |= equal & Choice::from(u8::from(sealed));
            if bool::from(equal)
                && candidate.is_some()
                && last_accepted_step.is_none_or(|last| step > last)
            {
                accepted = Some(accepted.map_or(step, |prior: u64| prior.max(step)));
            }
        }
        Ok(if bool::from(replayed) { None } else { accepted })
    }

    fn code_at_step(&self, step: u64) -> Result<Zeroizing<[u8; 6]>, MfaError> {
        let digest = if self.authenticator.sha1() {
            hmac_digest::<Hmac<Sha1>>(self.bytes.as_ref(), step)?
        } else {
            hmac_digest::<Hmac<Sha256>>(self.bytes.as_ref(), step)?
        };
        let offset = usize::from(digest[digest.len() - 1] & 0x0f);
        let mut value = (u32::from(digest[offset] & 0x7f) << 24)
            | (u32::from(digest[offset + 1]) << 16)
            | (u32::from(digest[offset + 2]) << 8)
            | u32::from(digest[offset + 3]);
        drop(digest);
        value %= 1_000_000;
        let mut output = Zeroizing::new([b'0'; 6]);
        for digit in output.iter_mut().rev() {
            *digit = b'0' + (value % 10) as u8;
            value /= 10;
        }
        value.zeroize();
        Ok(output)
    }
}

fn time_step(server_now_ms: i64) -> Result<u64, MfaError> {
    let now = u64::try_from(server_now_ms).map_err(|_| MfaError::InvalidTimestamp)?;
    Ok(now / TOTP_PERIOD_MS as u64)
}

fn hmac_digest<M: Mac + hmac::digest::KeyInit>(
    key: &[u8],
    step: u64,
) -> Result<Zeroizing<Vec<u8>>, MfaError> {
    let mut mac =
        <M as hmac::digest::KeyInit>::new_from_slice(key).map_err(|_| MfaError::InvalidSecret)?;
    mac.update(&step.to_be_bytes());
    let mut bytes = mac.finalize().into_bytes();
    let digest = Zeroizing::new(bytes.to_vec());
    bytes[..].zeroize();
    Ok(digest)
}

fn valid_label(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)
}

fn percent_encode(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut output = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            output.push(char::from(byte));
        } else {
            output.push('%');
            output.push(char::from(HEX[usize::from(byte >> 4)]));
            output.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    output
}

/// Nonsecret metadata, keyed by the Owner to an employee + enrolled credential,
/// not independently per browser/session. No serde path trusts a request body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MfaAttemptState {
    failed_attempts: u8,
    locked_until_ms: Option<i64>,
    last_observed_ms: i64,
    last_accepted_step: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MfaDecision {
    Accepted { step: u64 },
    Rejected { remaining_attempts: u8 },
    CoolingDown { until_ms: i64 },
}

/// Planning the same state twice can accept twice. Only a locked repository
/// transaction/CAS on the entire expected state may consume a single winner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MfaAttemptIntent {
    expected: MfaAttemptState,
    next: MfaAttemptState,
    decision: MfaDecision,
}

impl MfaAttemptIntent {
    pub fn expected_state(&self) -> MfaAttemptState {
        self.expected
    }

    pub fn next_state(&self) -> MfaAttemptState {
        self.next
    }

    pub fn decision(&self) -> MfaDecision {
        self.decision
    }

    /// A provisional domain record, not a committed session assurance claim.
    /// The Owner may persist/attach it only after atomically committing this
    /// accepted intent and rechecking the same employee/credential/family.
    pub fn plan_freshness(&self, binding: MfaBinding) -> Result<Option<MfaFreshness>, MfaError> {
        if !matches!(self.decision, MfaDecision::Accepted { .. }) {
            return Ok(None);
        }
        let verified_at_ms = self.next.last_observed_ms;
        let expires_at_ms = verified_at_ms
            .checked_add(MFA_FRESHNESS_MS)
            .ok_or(MfaError::TimeOverflow)?;
        Ok(Some(MfaFreshness {
            binding,
            verified_at_ms,
            expires_at_ms,
        }))
    }
}

impl MfaAttemptState {
    pub fn start(server_now_ms: i64) -> Result<Self, MfaError> {
        Self::restore(0, None, server_now_ms, None)
    }

    /// Expired but structurally valid cooldowns may be restored; only a later
    /// authoritative-time verification decides whether their deadline elapsed.
    pub fn restore(
        failed_attempts: u8,
        locked_until_ms: Option<i64>,
        last_observed_ms: i64,
        last_accepted_step: Option<u64>,
    ) -> Result<Self, MfaError> {
        let current = time_step(last_observed_ms)?;
        if failed_attempts > MFA_FAILURE_LIMIT
            || (failed_attempts == MFA_FAILURE_LIMIT) != locked_until_ms.is_some()
            || locked_until_ms.is_some_and(|until| until <= last_observed_ms)
            || last_accepted_step
                .is_some_and(|step| current.checked_add(1).is_none_or(|max| step > max))
        {
            return Err(MfaError::InvalidState);
        }
        Ok(Self {
            failed_attempts,
            locked_until_ms,
            last_observed_ms,
            last_accepted_step,
        })
    }

    pub fn failed_attempts(&self) -> u8 {
        self.failed_attempts
    }

    pub fn locked_until_ms(&self) -> Option<i64> {
        self.locked_until_ms
    }

    pub fn last_accepted_step(&self) -> Option<u64> {
        self.last_accepted_step
    }

    pub fn last_observed_ms(&self) -> i64 {
        self.last_observed_ms
    }

    pub fn plan_verification(
        &self,
        secret: &TotpSecret,
        code: &str,
        server_now_ms: i64,
    ) -> Result<MfaAttemptIntent, MfaError> {
        time_step(server_now_ms)?;
        if server_now_ms < self.last_observed_ms {
            return Err(MfaError::ClockRollback);
        }
        let mut next = Self {
            last_observed_ms: server_now_ms,
            ..*self
        };
        let decision = if let Some(until_ms) = self.locked_until_ms
            && server_now_ms < until_ms
        {
            MfaDecision::CoolingDown { until_ms }
        } else {
            // The original deadline is fixed. At equality a new bounded attempt
            // is possible, not a clock-induced extension or implicit success.
            next.locked_until_ms = None;
            if self.locked_until_ms.is_some() {
                next.failed_attempts = 0;
            }
            let matched = match secret.verify(code, server_now_ms, self.last_accepted_step) {
                Ok(value) => value,
                Err(MfaError::InvalidCode) => None,
                Err(error) => return Err(error),
            };
            if let Some(step) = matched {
                next.failed_attempts = 0;
                next.last_accepted_step = Some(step);
                MfaDecision::Accepted { step }
            } else {
                next.failed_attempts = next
                    .failed_attempts
                    .checked_add(1)
                    .ok_or(MfaError::InvalidState)?;
                if next.failed_attempts == MFA_FAILURE_LIMIT {
                    let until_ms = server_now_ms
                        .checked_add(MFA_COOLDOWN_MS)
                        .ok_or(MfaError::TimeOverflow)?;
                    next.locked_until_ms = Some(until_ms);
                    MfaDecision::CoolingDown { until_ms }
                } else {
                    MfaDecision::Rejected {
                        remaining_attempts: MFA_FAILURE_LIMIT - next.failed_attempts,
                    }
                }
            }
        };
        Ok(MfaAttemptIntent {
            expected: *self,
            next,
            decision,
        })
    }
}

/// Server-owned identity binding. A different tenant (including platform
/// versus tenant) or stable credential family cannot reuse freshness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MfaBinding {
    subject_id: String,
    tenant_id: Option<String>,
    credential_family_id: String,
}

impl MfaBinding {
    pub fn new(
        subject_id: String,
        tenant_id: Option<String>,
        credential_family_id: String,
    ) -> Result<Self, MfaError> {
        let valid = |value: &str| {
            !value.trim().is_empty() && value.len() <= 128 && !value.chars().any(char::is_control)
        };
        if !valid(&subject_id)
            || !valid(&credential_family_id)
            || tenant_id.as_deref().is_some_and(|tenant| !valid(tenant))
        {
            return Err(MfaError::InvalidBinding);
        }
        Ok(Self {
            subject_id,
            tenant_id,
            credential_family_id,
        })
    }
}

/// In-memory freshness candidate. It cannot be deserialized from JWT/header/JSON.
/// Trusted session storage, credential epoch/revocation and atomic issuance are
/// not implemented here. A refresh operation must never extend this timestamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MfaFreshness {
    binding: MfaBinding,
    verified_at_ms: i64,
    expires_at_ms: i64,
}

impl MfaFreshness {
    pub fn verified_at_ms(&self) -> i64 {
        self.verified_at_ms
    }

    pub fn expires_at_ms(&self) -> i64 {
        self.expires_at_ms
    }

    pub fn check(&self, expected: &MfaBinding, server_now_ms: i64) -> Result<(), MfaError> {
        time_step(server_now_ms)?;
        if &self.binding != expected {
            return Err(MfaError::BindingMismatch);
        }
        if server_now_ms < self.verified_at_ms {
            return Err(MfaError::FutureVerification);
        }
        if server_now_ms >= self.expires_at_ms {
            return Err(MfaError::FreshnessExpired);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: [u8; 32] = *b"12345678901234567890123456789012";
    const NOW: i64 = 1_234_567_890_000;

    fn secret() -> TotpSecret {
        TotpSecret::from_bytes(Zeroizing::new(SEED), Authenticator::Flare)
    }

    fn code(secret: &TotpSecret, step: u64) -> Zeroizing<String> {
        Zeroizing::new(String::from_utf8(secret.code_at_step(step).unwrap().to_vec()).unwrap())
    }

    fn binding(subject: &str, tenant: Option<&str>, family: &str) -> MfaBinding {
        MfaBinding::new(subject.into(), tenant.map(str::to_owned), family.into()).unwrap()
    }

    #[test]
    fn mfa_001_rfc6238_sha256_vectors_truncated_to_six_digits() {
        // RFC 6238 Appendix B uses an explicitly different 32-byte SHA-256 seed.
        for (seconds, expected) in [
            (59, "119246"),
            (1_111_111_109, "084774"),
            (1_111_111_111, "062674"),
            (1_234_567_890, "819424"),
            (2_000_000_000, "698825"),
            (20_000_000_000, "737706"),
        ] {
            assert_eq!(
                secret().verify(expected, seconds * 1_000, None),
                Ok(Some(seconds as u64 / 30))
            );
        }
    }

    #[test]
    fn mfa_002_fixed_window_accepts_adjacent_but_not_two_steps() {
        let secret = secret();
        let current = time_step(NOW).unwrap();
        for step in current - 1..=current + 1 {
            assert_eq!(
                secret.verify(&code(&secret, step), NOW, None),
                Ok(Some(step))
            );
        }
        for step in [current - 2, current + 2] {
            assert_eq!(secret.verify(&code(&secret, step), NOW, None), Ok(None));
        }
    }

    #[test]
    fn mfa_003_exact_ascii_six_digits_no_trim_or_unicode() {
        for invalid in [
            "",
            "12345",
            "1234567",
            " 12345",
            "123456\n",
            "１２３４５６",
            "123a56",
            "١٢٣٤٥٦",
        ] {
            assert_eq!(
                secret().verify(invalid, NOW, None),
                Err(MfaError::InvalidCode)
            );
        }
    }

    #[test]
    fn mfa_004_last_counter_denies_equal_and_lower_even_in_window() {
        let secret = secret();
        let step = time_step(NOW).unwrap();
        let current = code(&secret, step);
        assert_eq!(secret.verify(&current, NOW, Some(step)), Ok(None));
        assert_eq!(secret.verify(&current, NOW, Some(step + 1)), Ok(None));
        assert_eq!(secret.verify(&current, NOW, Some(step - 1)), Ok(Some(step)));
    }

    #[test]
    fn mfa_005_epoch_zero_has_no_negative_window_and_max_time_does_not_wrap() {
        let secret = secret();
        assert_eq!(secret.verify(&code(&secret, 0), 0, None), Ok(Some(0)));
        assert_eq!(
            secret.verify("123456", -1, None),
            Err(MfaError::InvalidTimestamp)
        );
        let max = time_step(i64::MAX).unwrap();
        assert_eq!(
            secret.verify(&code(&secret, max), i64::MAX, None),
            Ok(Some(max))
        );
        assert_eq!(
            secret.verify(&code(&secret, max), i64::MAX, Some(u64::MAX)),
            Ok(None)
        );
    }

    #[test]
    fn mfa_006_secret_generation_and_uri_are_explicit_and_algorithm_pinned() {
        assert!(TotpSecret::generate(Authenticator::Google).is_ok());
        for (authenticator, algorithm) in [
            (Authenticator::Flare, "SHA256"),
            (Authenticator::Google, "SHA1"),
            (Authenticator::Microsoft, "SHA1"),
        ] {
            TotpSecret::from_bytes(Zeroizing::new(SEED), authenticator)
                .provisioning_uri("Flare IM", "员工:a/b@example.test")
                .unwrap()
                .expose_once(|uri| {
                    assert!(uri.starts_with(
                        "otpauth://totp/Flare%20IM:%E5%91%98%E5%B7%A5%3Aa%2Fb%40example.test?secret="
                    ));
                    assert!(uri.contains(&format!(
                        "&issuer=Flare%20IM&algorithm={algorithm}&digits=6&period=30"
                    )));
                    assert!(!uri.contains("=="));
                });
        }
    }

    #[test]
    fn mfa_006b_google_and_microsoft_use_sha1_codes() {
        // The same 32-byte seed under HMAC-SHA1; computed independently with Python's hmac, which
        // reproduces RFC 6238 Appendix B's SHA-1 vectors for its 20-byte seed.
        for authenticator in [Authenticator::Google, Authenticator::Microsoft] {
            let secret = TotpSecret::from_bytes(Zeroizing::new(SEED), authenticator);
            for (seconds, expected) in [
                (59, "599872"),
                (1_111_111_109, "138967"),
                (1_111_111_111, "201283"),
                (1_234_567_890, "012961"),
                (2_000_000_000, "931087"),
                (20_000_000_000, "573920"),
            ] {
                assert_eq!(
                    secret.verify(expected, seconds * 1_000, None),
                    Ok(Some(seconds as u64 / 30))
                );
            }
            // A SHA-256 code from the Flare vectors is not accepted by a SHA-1 credential.
            assert_eq!(secret.verify("119246", 59_000, None), Ok(None));
        }
    }

    #[test]
    fn mfa_006c_authenticator_names_round_trip_and_reject_others() {
        for authenticator in [
            Authenticator::Google,
            Authenticator::Microsoft,
            Authenticator::Flare,
        ] {
            assert_eq!(
                Authenticator::parse(authenticator.as_str()),
                Ok(authenticator)
            );
        }
        for invalid in ["", "Google", "authy", " flare"] {
            assert_eq!(
                Authenticator::parse(invalid),
                Err(MfaError::InvalidAuthenticator)
            );
        }
    }

    #[test]
    fn mfa_007_uri_rejects_empty_control_and_oversize_labels() {
        for invalid in ["", "  ", "issuer\n", &"a".repeat(257)] {
            assert!(matches!(
                secret().provisioning_uri(invalid, "a"),
                Err(MfaError::InvalidLabel)
            ));
            assert!(matches!(
                secret().provisioning_uri("issuer", invalid),
                Err(MfaError::InvalidLabel)
            ));
        }
    }

    #[test]
    fn mfa_008_accepted_plan_returns_expected_next_without_mutating_snapshot() {
        let original = MfaAttemptState::start(NOW).unwrap();
        let intent = original
            .plan_verification(&secret(), "819424", NOW)
            .unwrap();
        assert_eq!(intent.expected_state(), original);
        assert_eq!(original.last_accepted_step(), None);
        assert_eq!(
            intent.decision(),
            MfaDecision::Accepted {
                step: time_step(NOW).unwrap()
            }
        );
        assert_eq!(
            intent.next_state().last_accepted_step(),
            Some(time_step(NOW).unwrap())
        );
        assert_eq!(intent.next_state().failed_attempts(), 0);
    }

    #[test]
    fn mfa_009_five_rejections_start_one_fixed_five_minute_cooldown() {
        let mut state = MfaAttemptState::start(NOW).unwrap();
        for failures in 1..=MFA_FAILURE_LIMIT {
            let intent = state.plan_verification(&secret(), "bad", NOW).unwrap();
            state = intent.next_state();
            assert_eq!(state.failed_attempts(), failures);
            if failures < MFA_FAILURE_LIMIT {
                assert_eq!(
                    intent.decision(),
                    MfaDecision::Rejected {
                        remaining_attempts: MFA_FAILURE_LIMIT - failures
                    }
                );
            } else {
                assert_eq!(
                    intent.decision(),
                    MfaDecision::CoolingDown {
                        until_ms: NOW + MFA_COOLDOWN_MS
                    }
                );
            }
        }
        assert_eq!(state.locked_until_ms(), Some(NOW + MFA_COOLDOWN_MS));
    }

    #[test]
    fn mfa_010_cooldown_even_rejects_correct_code_without_extending_deadline() {
        let state = MfaAttemptState::restore(5, Some(NOW + MFA_COOLDOWN_MS), NOW, None).unwrap();
        let intent = state
            .plan_verification(&secret(), "819424", NOW + 1)
            .unwrap();
        assert_eq!(
            intent.decision(),
            MfaDecision::CoolingDown {
                until_ms: NOW + MFA_COOLDOWN_MS
            }
        );
        assert_eq!(
            intent.next_state().locked_until_ms(),
            state.locked_until_ms()
        );
        assert_eq!(intent.next_state().last_observed_ms(), NOW + 1);
        assert_eq!(intent.next_state().last_accepted_step(), None);
    }

    #[test]
    fn mfa_011_cooldown_boundary_allows_new_attempt_not_implicit_success() {
        let state = MfaAttemptState::restore(5, Some(NOW + MFA_COOLDOWN_MS), NOW, None).unwrap();
        let rejected = state
            .plan_verification(&secret(), "bad", NOW + MFA_COOLDOWN_MS)
            .unwrap();
        assert_eq!(
            rejected.decision(),
            MfaDecision::Rejected {
                remaining_attempts: 4
            }
        );
        assert_eq!(rejected.next_state().locked_until_ms(), None);
        assert_eq!(rejected.next_state().failed_attempts(), 1);
        let now = NOW + MFA_COOLDOWN_MS;
        let secret = secret();
        let accepted = state
            .plan_verification(&secret, &code(&secret, time_step(now).unwrap()), now)
            .unwrap();
        assert!(matches!(accepted.decision(), MfaDecision::Accepted { .. }));
        assert_eq!(accepted.next_state().failed_attempts(), 0);
    }

    #[test]
    fn mfa_012_clock_rollback_and_invalid_timestamp_never_unlock_or_change_state() {
        let state = MfaAttemptState::restore(5, Some(NOW + MFA_COOLDOWN_MS), NOW, None).unwrap();
        assert_eq!(
            state.plan_verification(&secret(), "819424", NOW - 1),
            Err(MfaError::ClockRollback)
        );
        assert_eq!(
            state.plan_verification(&secret(), "819424", -1),
            Err(MfaError::InvalidTimestamp)
        );
        assert_eq!(state.failed_attempts(), 5);
        assert_eq!(state.last_observed_ms(), NOW);
    }

    #[test]
    fn mfa_013_invalid_persisted_states_are_rejected() {
        for (failures, until, observed, step) in [
            (6, None, NOW, None),
            (5, None, NOW, None),
            (4, Some(NOW + 1), NOW, None),
            (5, Some(NOW), NOW, None),
            (5, Some(-1), NOW, None),
            (0, None, NOW, Some(u64::MAX)),
        ] {
            assert_eq!(
                MfaAttemptState::restore(failures, until, observed, step),
                Err(MfaError::InvalidState)
            );
        }
        assert_eq!(MfaAttemptState::start(-1), Err(MfaError::InvalidTimestamp));
    }

    #[test]
    fn mfa_014_success_resets_failures_but_replay_counts_as_rejection() {
        let state = MfaAttemptState::restore(4, None, NOW, None).unwrap();
        let success = state
            .plan_verification(&secret(), "819424", NOW)
            .unwrap()
            .next_state();
        assert_eq!(success.failed_attempts(), 0);
        let replay = success.plan_verification(&secret(), "819424", NOW).unwrap();
        assert_eq!(
            replay.decision(),
            MfaDecision::Rejected {
                remaining_attempts: 4
            }
        );
        assert_eq!(
            replay.next_state().last_accepted_step(),
            success.last_accepted_step()
        );
    }

    #[test]
    fn mfa_015_two_same_snapshot_plans_are_not_durable_single_consumption() {
        let state = MfaAttemptState::start(NOW).unwrap();
        let first = state.plan_verification(&secret(), "819424", NOW).unwrap();
        let concurrent = state.plan_verification(&secret(), "819424", NOW).unwrap();
        assert_eq!(
            first, concurrent,
            "the Owner must arbitrate the expected state in one transaction"
        );
        assert_eq!(
            first
                .next_state()
                .plan_verification(&secret(), "819424", NOW)
                .unwrap()
                .decision(),
            MfaDecision::Rejected {
                remaining_attempts: 4
            }
        );
    }

    #[test]
    fn mfa_016_failure_cooldown_overflow_fails_closed() {
        let state = MfaAttemptState::restore(4, None, i64::MAX, None).unwrap();
        assert_eq!(
            state.plan_verification(&secret(), "bad", i64::MAX),
            Err(MfaError::TimeOverflow)
        );
        assert_eq!(state.failed_attempts(), 4);
    }

    #[test]
    fn mfa_017_only_accepted_plan_can_create_freshness_candidate() {
        let state = MfaAttemptState::start(NOW).unwrap();
        let identity = binding("11", Some("101"), "family-a");
        let rejected = state.plan_verification(&secret(), "bad", NOW).unwrap();
        assert_eq!(rejected.plan_freshness(identity.clone()), Ok(None));
        let accepted = state.plan_verification(&secret(), "819424", NOW).unwrap();
        let fresh = accepted.plan_freshness(identity.clone()).unwrap().unwrap();
        assert_eq!(fresh.verified_at_ms(), NOW);
        assert_eq!(fresh.expires_at_ms(), NOW + MFA_FRESHNESS_MS);
        assert_eq!(fresh.check(&identity, NOW), Ok(()));
    }

    #[test]
    fn mfa_018_freshness_deadline_is_exclusive_and_future_records_fail() {
        let state = MfaAttemptState::start(NOW).unwrap();
        let identity = binding("11", Some("101"), "family-a");
        let fresh = state
            .plan_verification(&secret(), "819424", NOW)
            .unwrap()
            .plan_freshness(identity.clone())
            .unwrap()
            .unwrap();
        assert_eq!(fresh.check(&identity, NOW + MFA_FRESHNESS_MS - 1), Ok(()));
        assert_eq!(
            fresh.check(&identity, NOW + MFA_FRESHNESS_MS),
            Err(MfaError::FreshnessExpired)
        );
        assert_eq!(
            fresh.check(&identity, NOW - 1),
            Err(MfaError::FutureVerification)
        );
        assert_eq!(fresh.check(&identity, -1), Err(MfaError::InvalidTimestamp));
    }

    #[test]
    fn mfa_019_freshness_binds_subject_tenant_and_stable_family() {
        let identity = binding("11", Some("101"), "family-a");
        let fresh = MfaAttemptState::start(NOW)
            .unwrap()
            .plan_verification(&secret(), "819424", NOW)
            .unwrap()
            .plan_freshness(identity)
            .unwrap()
            .unwrap();
        for other in [
            binding("12", Some("101"), "family-a"),
            binding("11", Some("102"), "family-a"),
            binding("11", None, "family-a"),
            binding("11", Some("101"), "family-b"),
        ] {
            assert_eq!(fresh.check(&other, NOW), Err(MfaError::BindingMismatch));
        }
    }

    #[test]
    fn mfa_020_invalid_bindings_and_freshness_time_overflow_fail_closed() {
        for (subject, tenant, family) in [
            ("", None, "a"),
            ("a", Some(""), "b"),
            ("a", None, " "),
            ("a\n", None, "b"),
        ] {
            assert_eq!(
                MfaBinding::new(subject.into(), tenant.map(str::to_owned), family.into()),
                Err(MfaError::InvalidBinding)
            );
        }
        let now = i64::MAX;
        let secret = secret();
        let accepted = MfaAttemptState::start(now)
            .unwrap()
            .plan_verification(&secret, &code(&secret, time_step(now).unwrap()), now)
            .unwrap();
        assert_eq!(
            accepted.plan_freshness(binding("11", None, "family")),
            Err(MfaError::TimeOverflow)
        );
    }

    #[test]
    fn mfa_021_adjacent_six_digit_collision_consumes_highest_matching_step() {
        // Public RFC seed fixture, independently computed with Python stdlib HMAC.
        let secret = secret();
        let now = 398_541 * TOTP_PERIOD_MS;
        assert_eq!(code(&secret, 398_541).as_str(), "728233");
        assert_eq!(code(&secret, 398_542).as_str(), "728233");
        assert_eq!(secret.verify("728233", now, None), Ok(Some(398_542)));
        assert_eq!(secret.verify("728233", now, Some(398_541)), Ok(None));
        assert_eq!(secret.verify("728233", now, Some(398_542)), Ok(None));
    }

    #[test]
    fn mfa_022_replanning_freshness_cannot_slide_its_verification_timestamp() {
        let identity = binding("11", None, "family-a");
        let intent = MfaAttemptState::start(NOW)
            .unwrap()
            .plan_verification(&secret(), "819424", NOW)
            .unwrap();
        let original = intent.plan_freshness(identity.clone()).unwrap().unwrap();
        let later = intent.plan_freshness(identity.clone()).unwrap().unwrap();
        assert_eq!(later, original);
        assert_eq!(
            later.check(&identity, NOW + MFA_FRESHNESS_MS),
            Err(MfaError::FreshnessExpired)
        );
    }

    #[test]
    fn mfa_023_next_state_rejects_same_digits_across_a_moving_window_collision() {
        let secret = secret();
        let first_now = 398_540 * TOTP_PERIOD_MS;
        let first = MfaAttemptState::start(first_now)
            .unwrap()
            .plan_verification(&secret, "728233", first_now)
            .unwrap();
        assert_eq!(first.decision(), MfaDecision::Accepted { step: 398_541 });
        let replay = first
            .next_state()
            .plan_verification(&secret, "728233", first_now + TOTP_PERIOD_MS)
            .unwrap();
        assert_eq!(
            replay.decision(),
            MfaDecision::Rejected {
                remaining_attempts: 4
            }
        );
        assert_eq!(replay.next_state().last_accepted_step(), Some(398_541));
        assert_eq!(replay.next_state().failed_attempts(), 1);
        assert_eq!(
            replay.plan_freshness(binding("11", None, "family")),
            Ok(None)
        );
    }

    #[test]
    fn mfa_024_same_digits_may_naturally_recur_after_the_sealed_step_leaves_window() {
        // Independent Python stdlib HMAC fixture for the public RFC test seed.
        let secret = secret();
        assert_eq!(code(&secret, 1_256_219).as_str(), "728233");
        let state =
            MfaAttemptState::restore(0, None, 398_541 * TOTP_PERIOD_MS, Some(398_541)).unwrap();
        let natural = state
            .plan_verification(&secret, "728233", 1_256_219 * TOTP_PERIOD_MS)
            .unwrap();
        assert_eq!(
            natural.decision(),
            MfaDecision::Accepted { step: 1_256_219 }
        );
        assert_eq!(natural.next_state().last_accepted_step(), Some(1_256_219));
    }

    #[test]
    fn mfa_025_intervening_acceptance_does_not_reopen_an_older_sealed_window_code() {
        // N and N+2 collide, while N+1 is different. Checking only the most
        // recently accepted counter's digits would let the first OTP reappear.
        let secret = secret();
        let first_now = 2_571_943 * TOTP_PERIOD_MS;
        assert_eq!(code(&secret, 2_571_944).as_str(), "459569");
        assert_eq!(code(&secret, 2_571_945).as_str(), "913889");
        assert_eq!(code(&secret, 2_571_946).as_str(), "459569");
        let first = MfaAttemptState::start(first_now)
            .unwrap()
            .plan_verification(&secret, "459569", first_now)
            .unwrap();
        assert_eq!(first.decision(), MfaDecision::Accepted { step: 2_571_944 });
        let middle = first
            .next_state()
            .plan_verification(&secret, "913889", first_now + TOTP_PERIOD_MS)
            .unwrap();
        assert_eq!(middle.decision(), MfaDecision::Accepted { step: 2_571_945 });
        let replay = middle
            .next_state()
            .plan_verification(&secret, "459569", first_now + 2 * TOTP_PERIOD_MS)
            .unwrap();
        assert_eq!(
            replay.decision(),
            MfaDecision::Rejected {
                remaining_attempts: 4
            }
        );
        assert_eq!(replay.next_state().last_accepted_step(), Some(2_571_945));
    }
}
