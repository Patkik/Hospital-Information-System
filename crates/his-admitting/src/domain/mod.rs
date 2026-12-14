//! Framework-agnostic domain models, repository traits, and error enums for `his-admitting`.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use his_admin::domain::RolloutState;
use his_core::domain::philhealth::{PhilHealthPen, PhilHealthPin, PhilHealthValidationError};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Pre-charted scheduled visits auto-expire after 30 days if the patient is a no-show.
pub const PRECHART_NO_SHOW_TTL_DAYS: i64 = 30;

/// Strongly-typed tenant boundary identifier (fail-closed: nil UUID is rejected).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TenantId(Uuid);

impl TenantId {
    /// Parses a non-nil tenant UUID.
    pub fn parse(raw: &str) -> Result<Self, AdmittingDomainError> {
        let parsed =
            Uuid::parse_str(raw.trim()).map_err(|_| AdmittingDomainError::InvalidTenantContext)?;
        if parsed.is_nil() {
            return Err(AdmittingDomainError::InvalidTenantContext);
        }
        Ok(Self(parsed))
    }

    /// Returns the underlying UUID value.
    #[must_use]
    pub fn as_uuid(self) -> Uuid {
        self.0
    }

    /// Constructs from a verified non-nil UUID.
    pub fn from_uuid(id: Uuid) -> Result<Self, AdmittingDomainError> {
        if id.is_nil() {
            return Err(AdmittingDomainError::InvalidTenantContext);
        }
        Ok(Self(id))
    }
}

/// Medical Record Number (MRN#) scoped to a tenant.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Mrn(String);

impl Mrn {
    /// Validates and constructs an MRN# (`MRN-` prefix plus 4..=20 ASCII alphanumerics).
    pub fn parse(raw: &str) -> Result<Self, AdmittingDomainError> {
        let normalized = raw.trim();
        let suffix = normalized
            .strip_prefix("MRN-")
            .ok_or(AdmittingDomainError::InvalidMrnFormat)?;
        let valid_len = (4..=20).contains(&suffix.len());
        if !valid_len || !suffix.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(AdmittingDomainError::InvalidMrnFormat);
        }
        Ok(Self(normalized.to_owned()))
    }

    /// Returns the MRN string representation.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Encounter Account # scoped to a single admission/visit.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EncounterAccountNumber(String);

impl EncounterAccountNumber {
    /// Validates and constructs an encounter account number (`ACCT-` prefix).
    pub fn parse(raw: &str) -> Result<Self, AdmittingDomainError> {
        let normalized = raw.trim();
        let suffix = normalized
            .strip_prefix("ACCT-")
            .ok_or(AdmittingDomainError::InvalidAccountNumber)?;
        if !(4..=24).contains(&suffix.len()) || !suffix.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(AdmittingDomainError::InvalidAccountNumber);
        }
        Ok(Self(normalized.to_owned()))
    }

    /// Returns the encounter account number string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Mandatory 3+1 patient verification gate (Full Legal Name, Legal Sex, DOB, MRN#).
/// Never auto-selects the first lookup row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreePlusOneVerification {
    pub expected_legal_name: String,
    pub expected_legal_sex: String,
    pub expected_dob: NaiveDate,
    pub expected_mrn: Mrn,
    pub provided_legal_name: String,
    pub provided_legal_sex: String,
    pub provided_dob: NaiveDate,
    pub provided_mrn: Mrn,
}

impl ThreePlusOneVerification {
    /// Enforces exact trimmed case-insensitive name/sex match plus exact DOB & MRN match.
    pub fn verify(&self) -> Result<(), AdmittingDomainError> {
        let name_ok = !self.expected_legal_name.trim().is_empty()
            && self
                .expected_legal_name
                .trim()
                .eq_ignore_ascii_case(self.provided_legal_name.trim());
        let sex_ok = !self.expected_legal_sex.trim().is_empty()
            && self
                .expected_legal_sex
                .trim()
                .eq_ignore_ascii_case(self.provided_legal_sex.trim());
        let dob_ok = self.expected_dob == self.provided_dob;
        let mrn_ok = self.expected_mrn == self.provided_mrn;

        if !(name_ok && sex_ok && dob_ok && mrn_ok) {
            return Err(AdmittingDomainError::ThreePlusOneMismatch);
        }
        Ok(())
    }
}

/// Pre-charted upcoming visit record with 30-day no-show auto-expiration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreChartRecord {
    pub scheduled_at: DateTime<Utc>,
    pub promoted: bool,
}

impl PreChartRecord {
    /// Returns `true` when unpromoted and 30+ days have elapsed since `scheduled_at`.
    #[must_use]
    pub fn is_expired_no_show(&self, now: DateTime<Utc>) -> bool {
        !self.promoted && (now - self.scheduled_at) >= Duration::days(PRECHART_NO_SHOW_TTL_DAYS)
    }
}

/// PhilHealth eCEWS eligibility check request (validated against `2-9-1` PIN/PEN).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EcewsEligibilityRequest {
    pub pin: PhilHealthPin,
    pub employer_pen: Option<PhilHealthPen>,
    pub rollout_state: RolloutState,
}

/// PhilHealth eCEWS eligibility response; suppresses manual PBEF when `"YES"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcewsEligibilityResult {
    pub eligible: bool,
    pub tracking_ref: String,
    pub manual_pbef_required: bool,
    pub rollout_state: RolloutState,
}

/// Executes PhilHealth eCEWS under `STAGED_MOCK` (zero outbound network calls) or fails closed
/// until live/pilot transport clients are wired in Phase 4.
pub fn evaluate_ecews_staged_mock(
    req: &EcewsEligibilityRequest,
) -> Result<EcewsEligibilityResult, AdmittingDomainError> {
    if req.rollout_state != RolloutState::StagedMock {
        return Err(AdmittingDomainError::ExternalPhilHealthNotWired);
    }
    let tracking_ref = format!("STAGED-ECEWS-{}", req.pin.last_four_digits());
    Ok(EcewsEligibilityResult {
        eligible: true,
        tracking_ref,
        manual_pbef_required: false,
        rollout_state: RolloutState::StagedMock,
    })
}

/// Public summary projection safe for cross-module domain interfaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatientChartSummary {
    pub tenant_id: TenantId,
    pub mrn: Mrn,
    pub encounter_account: Option<EncounterAccountNumber>,
    pub guarantor_verified: bool,
}

/// Framework-agnostic repository contract for patient admitting persistence.
#[async_trait::async_trait]
pub trait PatientAdmittingRepository: Send + Sync {
    /// Looks up a patient chart strictly within the caller's tenant boundary.
    async fn find_summary_by_mrn(
        &self,
        tenant_id: TenantId,
        mrn: &Mrn,
    ) -> Result<Option<PatientChartSummary>, AdmittingDomainError>;
}

/// Matchable domain errors for the Admitting bounded context.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum AdmittingDomainError {
    #[error("missing or invalid tenant context")]
    InvalidTenantContext,
    #[error("invalid MRN format; expected MRN-<4..20 alphanumerics>")]
    InvalidMrnFormat,
    #[error("invalid encounter account number; expected ACCT-<4..24 alphanumerics>")]
    InvalidAccountNumber,
    #[error("3+1 patient verification mismatch (Legal Name, Legal Sex, DOB, and MRN required)")]
    ThreePlusOneMismatch,
    #[error("PhilHealth identifier validation failed: {0}")]
    InvalidPhilHealthIdentifier(#[from] PhilHealthValidationError),
    #[error("PhilHealth PILOT/LIVE transport client is not yet connected")]
    ExternalPhilHealthNotWired,
    #[error("patient chart not found")]
    ChartNotFound,
    #[error("infrastructure persistence error")]
    PersistenceUnavailable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tenant_id_rejects_nil_uuid() {
        let result = TenantId::parse("00000000-0000-0000-0000-000000000000");
        assert_eq!(result, Err(AdmittingDomainError::InvalidTenantContext));
    }

    #[test]
    fn mrn_enforces_prefix_and_charset() {
        assert!(Mrn::parse("MRN-100452").is_ok());
        assert_eq!(
            Mrn::parse("100452"),
            Err(AdmittingDomainError::InvalidMrnFormat)
        );
        assert_eq!(
            Mrn::parse("MRN-12"),
            Err(AdmittingDomainError::InvalidMrnFormat)
        );
    }

    #[test]
    fn three_plus_one_verification_and_prechart_expiry_enforced() {
        let dob = NaiveDate::from_ymd_opt(1968, 4, 12).expect("dob");
        let mrn = Mrn::parse("MRN-8849201").expect("mrn");
        let valid = ThreePlusOneVerification {
            expected_legal_name: "Maria Elena Santos".to_owned(),
            expected_legal_sex: "F".to_owned(),
            expected_dob: dob,
            expected_mrn: mrn.clone(),
            provided_legal_name: "maria elena santos".to_owned(),
            provided_legal_sex: "f".to_owned(),
            provided_dob: dob,
            provided_mrn: mrn,
        };
        assert_eq!(valid.verify(), Ok(()));

        let wrong_dob = ThreePlusOneVerification {
            provided_dob: NaiveDate::from_ymd_opt(1968, 4, 13).expect("dob"),
            ..valid
        };
        assert_eq!(
            wrong_dob.verify(),
            Err(AdmittingDomainError::ThreePlusOneMismatch)
        );

        let scheduled = DateTime::parse_from_rfc3339("2026-01-01T08:00:00Z")
            .expect("dt")
            .with_timezone(&Utc);
        let prechart = PreChartRecord {
            scheduled_at: scheduled,
            promoted: false,
        };
        assert!(!prechart.is_expired_no_show(scheduled + Duration::days(29)));
        assert!(prechart.is_expired_no_show(scheduled + Duration::days(30)));
    }

    #[test]
    fn ecews_staged_mock_suppresses_manual_pbef_without_network() {
        let pin = PhilHealthPin::parse("12-345678901-2").expect("pin");
        let res = evaluate_ecews_staged_mock(&EcewsEligibilityRequest {
            pin,
            employer_pen: None,
            rollout_state: RolloutState::StagedMock,
        })
        .expect("staged mock ecews");
        assert!(res.eligible);
        assert!(!res.manual_pbef_required);
        assert_eq!(res.tracking_ref, "STAGED-ECEWS-9012");
        assert_eq!(res.rollout_state, RolloutState::StagedMock);
    }
}
