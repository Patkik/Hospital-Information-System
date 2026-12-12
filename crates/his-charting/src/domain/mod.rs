//! Framework-agnostic domain models, repository traits, and errors for `his-charting`.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Standard inpatient clinical shift window: 8 hours (28,800 seconds).
pub const STANDARD_SHIFT_HOURS: i64 = 8;

/// Strongly-typed tenant boundary identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TenantId(Uuid);

impl TenantId {
    /// Parses a non-nil tenant UUID.
    pub fn parse(raw: &str) -> Result<Self, ChartingDomainError> {
        let parsed =
            Uuid::parse_str(raw.trim()).map_err(|_| ChartingDomainError::InvalidTenantContext)?;
        if parsed.is_nil() {
            return Err(ChartingDomainError::InvalidTenantContext);
        }
        Ok(Self(parsed))
    }
}

/// Ward identifier within a hospital tenant.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WardId(String);

impl WardId {
    /// Validates a non-empty ward slug (`a-z`, `0-9`, `-`, `_`).
    pub fn parse(raw: &str) -> Result<Self, ChartingDomainError> {
        let slug = raw.trim();
        if slug.is_empty()
            || slug.len() > 64
            || !slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        {
            return Err(ChartingDomainError::InvalidWardId);
        }
        Ok(Self(slug.to_owned()))
    }
}

/// Enforced 8-hour ward shift assignment window paired with OpenFGA tuple lifecycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShiftWindow {
    pub tenant_id: TenantId,
    pub ward_id: WardId,
    pub started_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
}

impl ShiftWindow {
    /// Creates an exact 8-hour shift window starting at `started_at`.
    #[must_use]
    pub fn eight_hours_from(
        tenant_id: TenantId,
        ward_id: WardId,
        started_at: DateTime<Utc>,
    ) -> Self {
        Self {
            tenant_id,
            ward_id,
            started_at,
            ends_at: started_at + Duration::hours(STANDARD_SHIFT_HOURS),
        }
    }

    /// Returns `true` iff `now` falls strictly inside `[started_at, ends_at)`.
    #[must_use]
    pub fn is_active_at(&self, now: DateTime<Utc>) -> bool {
        now >= self.started_at && now < self.ends_at
    }
}

/// Framework-agnostic repository contract for ward roster and shift persistence.
pub trait WardShiftRepository: Send + Sync {
    /// Looks up an active shift window strictly within the caller's tenant boundary.
    fn find_active_shift(
        &self,
        tenant_id: TenantId,
        ward_id: &WardId,
    ) -> Result<Option<ShiftWindow>, ChartingDomainError>;
}

/// Matchable domain errors for `his-charting`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ChartingDomainError {
    #[error("missing or invalid tenant context")]
    InvalidTenantContext,
    #[error("invalid ward identifier")]
    InvalidWardId,
    #[error("shift window expired or signed out")]
    ShiftInactive,
    #[error("charting persistence unavailable")]
    PersistenceUnavailable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_hour_shift_expires_fail_closed_at_boundary() {
        let tenant = TenantId::parse("11111111-1111-4111-8111-111111111111").expect("tenant");
        let ward = WardId::parse("icu-1").expect("ward");
        let start = DateTime::parse_from_rfc3339("2026-06-01T07:00:00Z")
            .expect("start")
            .with_timezone(&Utc);
        let shift = ShiftWindow::eight_hours_from(tenant, ward, start);

        assert!(shift.is_active_at(start));
        assert!(shift.is_active_at(start + Duration::hours(7) + Duration::minutes(59)));
        assert!(!shift.is_active_at(start + Duration::hours(8)));
    }
}
