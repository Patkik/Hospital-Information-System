//! Framework-agnostic domain models, repository traits, and error enums for `his-admitting`.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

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

/// Public summary projection safe for cross-module domain interfaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatientChartSummary {
    pub tenant_id: TenantId,
    pub mrn: Mrn,
    pub encounter_account: Option<EncounterAccountNumber>,
    pub guarantor_verified: bool,
}

/// Framework-agnostic repository contract for patient admitting persistence.
pub trait PatientAdmittingRepository: Send + Sync {
    /// Looks up a patient chart strictly within the caller's tenant boundary.
    fn find_summary_by_mrn(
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
}
