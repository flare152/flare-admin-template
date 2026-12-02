//! Time-bounded staff elevation; no alternate permission or virtual role model.
use flare_admin_kernel::{Error, Result};
pub const REQUEST_LIFETIME_MS: i64 = 86_400_000;
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JitDecision {
    pub approve: bool,
    pub reason: String,
}
impl JitDecision {
    pub fn validate(&self) -> Result<()> {
        if self.reason.trim().is_empty()
            || self.reason.len() > 1024
            || self.reason.chars().any(|v| v.is_control() && v != '\n')
        {
            return Err(Error::bad(
                "JIT decision reason required (at most 1024 bytes)",
            ));
        }
        Ok(())
    }
}
pub struct JitElevation {
    pub role_id: String,
    pub duration_minutes: u16,
    pub reason: String,
}
impl JitElevation {
    pub fn validate(&self) -> Result<()> {
        if self.role_id.is_empty()
            || self.role_id.len() > 20
            || !self.role_id.bytes().all(|v| v.is_ascii_digit())
            || self.role_id.starts_with('0')
            || !(5..=60).contains(&self.duration_minutes)
            || self.reason.trim().is_empty()
            || self.reason.len() > 1024
            || self.reason.chars().any(|v| v.is_control() && v != '\n')
        {
            return Err(Error::bad(
                "invalid JIT role, reason or duration (5–60 minutes)",
            ));
        }
        Ok(())
    }
    pub fn binding_deadline(&self, now: i64, approver_deadline: Option<i64>) -> Result<i64> {
        self.validate()?;
        let expiry = now
            .checked_add(i64::from(self.duration_minutes) * 60_000)
            .ok_or(Error::Unavailable)?;
        let expiry = approver_deadline.map_or(expiry, |at| at.min(expiry));
        if expiry <= now {
            Err(Error::Forbidden)
        } else {
            Ok(expiry)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> JitElevation {
        JitElevation {
            role_id: "123".into(),
            duration_minutes: 30,
            reason: "owned incident".into(),
        }
    }
    #[test]
    fn jit_duration_is_bounded_and_not_renewed_by_replay() {
        let r = request();
        assert_eq!(r.binding_deadline(100, None).unwrap(), 1_800_100);
        assert_eq!(r.binding_deadline(100, Some(500)).unwrap(), 500);
        assert!(r.binding_deadline(100, Some(100)).is_err());
        assert!(r.binding_deadline(i64::MAX, None).is_err());
    }
    #[test]
    fn jit_does_not_accept_claimed_subject_or_permanent_duration() {
        for duration in [0, 4, 61, u16::MAX] {
            let mut r = request();
            r.duration_minutes = duration;
            assert!(r.validate().is_err());
        }
    }
    #[test]
    fn jit_reason_and_identifier_are_explicit() {
        for role in ["", "01", "0", "x", "1/2"] {
            let mut r = request();
            r.role_id = role.into();
            assert!(r.validate().is_err());
        }
        let mut r = request();
        r.reason = "界".repeat(342);
        assert!(r.validate().is_err());
        assert!(
            JitDecision {
                approve: true,
                reason: " ".into()
            }
            .validate()
            .is_err()
        );
    }
}
