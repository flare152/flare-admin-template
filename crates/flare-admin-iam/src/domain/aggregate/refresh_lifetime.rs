//! Pure employee refresh-session lifetime decisions, with an injected UTC millisecond clock.
//!
//! This module does not generate credentials, read a clock, persist a session, or revoke JWTs.
//! A rotation plan is only a compare-and-set intention. Persistence must atomically match the
//! stable session/family ID, presented refresh hash, expected generation, current credential
//! epoch and non-revoked employee/session state, then replace the hash and apply the next state.
//! Two callers can plan the same generation: only that future repository CAS may commit one.
//! Logout/password changes must serialize with that CAS and revoke the whole stable family,
//! not delete just the previously presented hash. None of that SQL/replay protection is wired
//! here; consumed-hash history, access-jti revocation and projection outbox remain separate.

use std::fmt;

pub const REFRESH_IDLE_TTL_MS: i64 = 12 * 60 * 60 * 1_000;
pub const REFRESH_ABSOLUTE_TTL_MS: i64 = 7 * 24 * 60 * 60 * 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshLifetimeError {
    InvalidTimestamp,
    InvalidTimeline,
    TimeOverflow,
    ClockRollback,
    Expired,
    Revoked,
    GenerationMismatch,
    GenerationExhausted,
}

impl fmt::Display for RefreshLifetimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidTimestamp => "refresh timestamp must be nonnegative UTC milliseconds",
            Self::InvalidTimeline => "refresh lifetime timeline is invalid",
            Self::TimeOverflow => "refresh lifetime timestamp overflow",
            Self::ClockRollback => "refresh clock moved backwards",
            Self::Expired => "refresh session expired",
            Self::Revoked => "refresh session revoked",
            Self::GenerationMismatch => "refresh generation does not match",
            Self::GenerationExhausted => "refresh generation exhausted",
        })
    }
}

impl std::error::Error for RefreshLifetimeError {}

/// Validated lifetime of one stable refresh family; neither deadline can be caller-mutated.
/// The absolute deadline always derives from the initial creation, never a later rotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefreshLifetime {
    created_at_ms: i64,
    last_rotated_at_ms: i64,
    absolute_expires_at_ms: i64,
    expires_at_ms: i64,
    generation: u64,
    revoked_at_ms: Option<i64>,
}

/// A local decision, not an acknowledgement that a rotation has been committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RotationIntent {
    expected_generation: u64,
    next_state: RefreshLifetime,
}

impl RotationIntent {
    pub fn expected_generation(&self) -> u64 {
        self.expected_generation
    }

    pub fn next_state(&self) -> RefreshLifetime {
        self.next_state
    }
}

impl RefreshLifetime {
    pub fn start(now_ms: i64) -> Result<Self, RefreshLifetimeError> {
        Self::restore(now_ms, now_ms, 0, None)
    }

    /// Restore a lifetime without trusting persisted derived deadlines. This validates only
    /// the mathematical state; the repository must separately verify hash/family/epoch/CAS.
    /// An expired but structurally valid lifetime can be restored and is denied by check_active.
    pub fn restore(
        created_at_ms: i64,
        last_rotated_at_ms: i64,
        generation: u64,
        revoked_at_ms: Option<i64>,
    ) -> Result<Self, RefreshLifetimeError> {
        if created_at_ms < 0 || last_rotated_at_ms < 0 || revoked_at_ms.is_some_and(|ms| ms < 0) {
            return Err(RefreshLifetimeError::InvalidTimestamp);
        }
        let absolute_expires_at_ms = created_at_ms
            .checked_add(REFRESH_ABSOLUTE_TTL_MS)
            .ok_or(RefreshLifetimeError::TimeOverflow)?;
        if last_rotated_at_ms < created_at_ms
            || last_rotated_at_ms >= absolute_expires_at_ms
            || revoked_at_ms.is_some_and(|ms| ms < last_rotated_at_ms)
        {
            return Err(RefreshLifetimeError::InvalidTimeline);
        }
        // Add only the bounded remaining lifetime: near i64::MAX the mathematical min
        // still equals the valid absolute deadline, without overflowing now + idle TTL.
        let remaining_ms = absolute_expires_at_ms
            .checked_sub(last_rotated_at_ms)
            .ok_or(RefreshLifetimeError::TimeOverflow)?;
        let expires_at_ms = last_rotated_at_ms
            .checked_add(remaining_ms.min(REFRESH_IDLE_TTL_MS))
            .ok_or(RefreshLifetimeError::TimeOverflow)?;
        Ok(Self {
            created_at_ms,
            last_rotated_at_ms,
            absolute_expires_at_ms,
            expires_at_ms,
            generation,
            revoked_at_ms,
        })
    }

    pub fn created_at_ms(&self) -> i64 {
        self.created_at_ms
    }

    pub fn last_rotated_at_ms(&self) -> i64 {
        self.last_rotated_at_ms
    }

    pub fn absolute_expires_at_ms(&self) -> i64 {
        self.absolute_expires_at_ms
    }

    pub fn expires_at_ms(&self) -> i64 {
        self.expires_at_ms
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn revoked_at_ms(&self) -> Option<i64> {
        self.revoked_at_ms
    }

    fn check_clock(&self, now_ms: i64) -> Result<(), RefreshLifetimeError> {
        if now_ms < 0 {
            return Err(RefreshLifetimeError::InvalidTimestamp);
        }
        let last_observed_ms = self.revoked_at_ms.unwrap_or(self.last_rotated_at_ms);
        if now_ms < last_observed_ms {
            return Err(RefreshLifetimeError::ClockRollback);
        }
        Ok(())
    }

    pub fn check_active(&self, now_ms: i64) -> Result<(), RefreshLifetimeError> {
        self.check_clock(now_ms)?;
        if self.revoked_at_ms.is_some() {
            return Err(RefreshLifetimeError::Revoked);
        }
        // Both idle and absolute expiry are exclusive: equality is already expired.
        if now_ms >= self.expires_at_ms {
            return Err(RefreshLifetimeError::Expired);
        }
        Ok(())
    }

    pub fn plan_rotation(
        &self,
        expected_generation: u64,
        now_ms: i64,
    ) -> Result<RotationIntent, RefreshLifetimeError> {
        self.check_active(now_ms)?;
        if expected_generation != self.generation {
            return Err(RefreshLifetimeError::GenerationMismatch);
        }
        let generation = self
            .generation
            .checked_add(1)
            .ok_or(RefreshLifetimeError::GenerationExhausted)?;
        Ok(RotationIntent {
            expected_generation,
            next_state: Self::restore(self.created_at_ms, now_ms, generation, None)?,
        })
    }

    /// Revoke even an expired family. Repeated revocation preserves its first timestamp.
    /// The rotation counter does not change: repository CAS must also require non-revoked
    /// state and serialize family revocation, not compare the generation alone.
    pub fn revoke(&self, now_ms: i64) -> Result<Self, RefreshLifetimeError> {
        self.check_clock(now_ms)?;
        if self.revoked_at_ms.is_some() {
            return Ok(*self);
        }
        Ok(Self {
            revoked_at_ms: Some(now_ms),
            ..*self
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;

    #[test]
    fn rsl_001_start_has_idle_and_fixed_absolute_deadlines() {
        let state = RefreshLifetime::start(NOW).unwrap();
        assert_eq!(state.created_at_ms(), NOW);
        assert_eq!(state.last_rotated_at_ms(), NOW);
        assert_eq!(state.expires_at_ms(), NOW + REFRESH_IDLE_TTL_MS);
        assert_eq!(
            state.absolute_expires_at_ms(),
            NOW + REFRESH_ABSOLUTE_TTL_MS
        );
        assert_eq!(state.generation(), 0);
        assert_eq!(state.revoked_at_ms(), None);
    }

    #[test]
    fn rsl_002_idle_expiry_is_exclusive() {
        let state = RefreshLifetime::start(NOW).unwrap();
        assert_eq!(state.check_active(state.expires_at_ms() - 1), Ok(()));
        assert_eq!(
            state.check_active(state.expires_at_ms()),
            Err(RefreshLifetimeError::Expired)
        );
        assert_eq!(
            state.plan_rotation(0, state.expires_at_ms()),
            Err(RefreshLifetimeError::Expired)
        );
    }

    #[test]
    fn rsl_003_rotation_slides_idle_but_preserves_creation_and_absolute() {
        let original = RefreshLifetime::start(NOW).unwrap();
        let intent = original
            .plan_rotation(0, NOW + REFRESH_IDLE_TTL_MS - 1)
            .unwrap();
        let next = intent.next_state();
        assert_eq!(intent.expected_generation(), 0);
        assert_eq!(next.generation(), 1);
        assert_eq!(next.created_at_ms(), original.created_at_ms());
        assert_eq!(
            next.absolute_expires_at_ms(),
            original.absolute_expires_at_ms()
        );
        assert_eq!(
            next.expires_at_ms(),
            next.last_rotated_at_ms() + REFRESH_IDLE_TTL_MS
        );
        assert_eq!(
            original.generation(),
            0,
            "planning never mutates or commits the original"
        );
    }

    #[test]
    fn rsl_004_absolute_deadline_caps_sliding_and_is_exclusive() {
        let absolute = NOW + REFRESH_ABSOLUTE_TTL_MS;
        let state = RefreshLifetime::restore(NOW, absolute - 2, 9, None).unwrap();
        let next = state.plan_rotation(9, absolute - 1).unwrap().next_state();
        assert_eq!(next.expires_at_ms(), absolute);
        assert_eq!(next.absolute_expires_at_ms(), absolute);
        assert_eq!(
            next.check_active(absolute),
            Err(RefreshLifetimeError::Expired)
        );
        assert_eq!(
            next.plan_rotation(10, absolute),
            Err(RefreshLifetimeError::Expired)
        );
    }

    #[test]
    fn rsl_005_old_generation_cannot_plan_against_next_state() {
        let next = RefreshLifetime::start(NOW)
            .unwrap()
            .plan_rotation(0, NOW)
            .unwrap()
            .next_state();
        assert_eq!(
            next.plan_rotation(0, NOW),
            Err(RefreshLifetimeError::GenerationMismatch)
        );
        assert_eq!(
            next.plan_rotation(2, NOW),
            Err(RefreshLifetimeError::GenerationMismatch)
        );
        assert!(next.plan_rotation(1, NOW).is_ok());
    }

    #[test]
    fn rsl_006_same_snapshot_produces_cas_intents_not_a_persistence_winner() {
        let state = RefreshLifetime::start(NOW).unwrap();
        let first = state.plan_rotation(0, NOW + 1).unwrap();
        let concurrent = state.plan_rotation(0, NOW + 1).unwrap();
        assert_eq!(
            first, concurrent,
            "a repository must arbitrate these intents atomically"
        );
        assert_eq!(state.generation(), 0);
        assert_eq!(first.expected_generation(), 0);
        assert_eq!(first.next_state().generation(), 1);
    }

    #[test]
    fn rsl_007_revocation_denies_rotation_without_extending_deadlines() {
        let state = RefreshLifetime::start(NOW).unwrap();
        let revoked = state.revoke(NOW + 1).unwrap();
        assert_eq!(revoked.expires_at_ms(), state.expires_at_ms());
        assert_eq!(revoked.generation(), state.generation());
        assert_eq!(
            revoked.check_active(NOW + 1),
            Err(RefreshLifetimeError::Revoked)
        );
        assert_eq!(
            revoked.plan_rotation(0, NOW + 2),
            Err(RefreshLifetimeError::Revoked)
        );
    }

    #[test]
    fn rsl_008_repeated_revoke_preserves_first_timestamp() {
        let revoked = RefreshLifetime::start(NOW)
            .unwrap()
            .revoke(NOW + 1)
            .unwrap();
        assert_eq!(revoked.revoke(NOW + 2), Ok(revoked));
        assert_eq!(revoked.revoked_at_ms(), Some(NOW + 1));
        assert_eq!(
            revoked.revoke(NOW),
            Err(RefreshLifetimeError::ClockRollback)
        );
    }

    #[test]
    fn rsl_009_expired_family_can_still_be_revoked() {
        let state = RefreshLifetime::start(NOW).unwrap();
        let revoked = state.revoke(state.absolute_expires_at_ms() + 1).unwrap();
        assert_eq!(
            revoked.revoked_at_ms(),
            Some(state.absolute_expires_at_ms() + 1)
        );
        assert_eq!(
            revoked.check_active(state.absolute_expires_at_ms() + 1),
            Err(RefreshLifetimeError::Revoked)
        );
    }

    #[test]
    fn rsl_010_clock_rollback_and_negative_time_fail_closed() {
        let state = RefreshLifetime::start(NOW).unwrap();
        assert_eq!(
            state.check_active(NOW - 1),
            Err(RefreshLifetimeError::ClockRollback)
        );
        assert_eq!(
            state.plan_rotation(0, NOW - 1),
            Err(RefreshLifetimeError::ClockRollback)
        );
        assert_eq!(
            state.revoke(NOW - 1),
            Err(RefreshLifetimeError::ClockRollback)
        );
        assert_eq!(
            state.check_active(-1),
            Err(RefreshLifetimeError::InvalidTimestamp)
        );
        assert_eq!(
            RefreshLifetime::start(-1),
            Err(RefreshLifetimeError::InvalidTimestamp)
        );
    }

    #[test]
    fn rsl_011_restore_rejects_malformed_timeline() {
        assert_eq!(
            RefreshLifetime::restore(NOW, NOW - 1, 0, None),
            Err(RefreshLifetimeError::InvalidTimeline)
        );
        assert_eq!(
            RefreshLifetime::restore(NOW, NOW + REFRESH_ABSOLUTE_TTL_MS, 1, None),
            Err(RefreshLifetimeError::InvalidTimeline)
        );
        assert_eq!(
            RefreshLifetime::restore(NOW, NOW + 2, 0, Some(NOW + 1)),
            Err(RefreshLifetimeError::InvalidTimeline)
        );
        assert_eq!(
            RefreshLifetime::restore(NOW, NOW, 0, Some(-1)),
            Err(RefreshLifetimeError::InvalidTimestamp)
        );
    }

    #[test]
    fn rsl_012_generation_overflow_does_not_wrap() {
        let state = RefreshLifetime::restore(NOW, NOW, u64::MAX, None).unwrap();
        assert_eq!(
            state.plan_rotation(u64::MAX, NOW),
            Err(RefreshLifetimeError::GenerationExhausted)
        );
        assert_eq!(state.generation(), u64::MAX);
    }

    #[test]
    fn rsl_013_absolute_time_overflow_does_not_wrap() {
        assert_eq!(
            RefreshLifetime::start(i64::MAX),
            Err(RefreshLifetimeError::TimeOverflow)
        );
        assert_eq!(
            RefreshLifetime::start(i64::MAX - REFRESH_ABSOLUTE_TTL_MS + 1),
            Err(RefreshLifetimeError::TimeOverflow)
        );
    }

    #[test]
    fn rsl_014_near_max_time_cap_avoids_unneeded_idle_overflow() {
        let created = i64::MAX - REFRESH_ABSOLUTE_TTL_MS;
        let state = RefreshLifetime::restore(created, i64::MAX - 2, 7, None).unwrap();
        let next = state.plan_rotation(7, i64::MAX - 1).unwrap().next_state();
        assert_eq!(next.expires_at_ms(), i64::MAX);
        assert_eq!(next.absolute_expires_at_ms(), i64::MAX);
        assert_eq!(
            next.check_active(i64::MAX),
            Err(RefreshLifetimeError::Expired)
        );
    }

    #[test]
    fn rsl_015_restoring_idle_expired_state_does_not_reactivate_it() {
        let state = RefreshLifetime::restore(NOW, NOW, 3, None).unwrap();
        assert_eq!(
            state.check_active(NOW + REFRESH_IDLE_TTL_MS + 1),
            Err(RefreshLifetimeError::Expired)
        );
        assert_eq!(
            state.plan_rotation(3, NOW + REFRESH_IDLE_TTL_MS + 1),
            Err(RefreshLifetimeError::Expired)
        );
    }

    #[test]
    fn rsl_016_utc_epoch_zero_is_a_valid_injected_time() {
        let state = RefreshLifetime::start(0).unwrap();
        assert_eq!(state.check_active(0), Ok(()));
        assert_eq!(state.expires_at_ms(), REFRESH_IDLE_TTL_MS);
        assert_eq!(state.absolute_expires_at_ms(), REFRESH_ABSOLUTE_TTL_MS);
    }
}
