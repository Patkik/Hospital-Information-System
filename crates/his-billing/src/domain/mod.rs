//! Framework-agnostic domain models, repository traits, and errors for `his-billing`.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Strongly-typed tenant boundary identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TenantId(Uuid);

impl TenantId {
    /// Parses a non-nil tenant UUID.
    pub fn parse(raw: &str) -> Result<Self, BillingDomainError> {
        let parsed =
            Uuid::parse_str(raw.trim()).map_err(|_| BillingDomainError::InvalidTenantContext)?;
        if parsed.is_nil() {
            return Err(BillingDomainError::InvalidTenantContext);
        }
        Ok(Self(parsed))
    }
}

/// Billing account identifier for Whole Account Review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BillingAccountId(Uuid);

impl BillingAccountId {
    /// Parses a non-nil billing account UUID.
    pub fn parse(raw: &str) -> Result<Self, BillingDomainError> {
        let parsed =
            Uuid::parse_str(raw.trim()).map_err(|_| BillingDomainError::InvalidAccountId)?;
        if parsed.is_nil() {
            return Err(BillingDomainError::InvalidAccountId);
        }
        Ok(Self(parsed))
    }
}

/// Exact monetary value stored in integer minor units (USD cents). Never uses `f32`/`f64`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MoneyCents(i64);

impl MoneyCents {
    /// Creates a non-negative charge amount in integer cents.
    pub fn non_negative(cents: i64) -> Result<Self, BillingDomainError> {
        if cents < 0 {
            return Err(BillingDomainError::NegativeChargeAmount);
        }
        Ok(Self(cents))
    }

    /// Checked addition preventing integer overflow in ledger rollups.
    pub fn checked_add(self, rhs: Self) -> Result<Self, BillingDomainError> {
        self.0
            .checked_add(rhs.0)
            .map(Self)
            .ok_or(BillingDomainError::LedgerOverflow)
    }

    /// Returns the raw integer cent value.
    #[must_use]
    pub fn as_i64(self) -> i64 {
        self.0
    }
}

/// 1-based ICD-10-CM diagnosis pointer linking a CPT/HCPCS charge line (1..=12 per X12 837P).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DiagnosisPointer(u8);

impl DiagnosisPointer {
    /// Validates a 1-based diagnosis pointer (`1..=12`).
    pub fn new(index: u8) -> Result<Self, BillingDomainError> {
        if !(1..=12).contains(&index) {
            return Err(BillingDomainError::InvalidDiagnosisPointer);
        }
        Ok(Self(index))
    }

    /// Returns the 1-based diagnosis pointer slot.
    #[must_use]
    pub fn index(self) -> u8 {
        self.0
    }
}

/// Links a CPT/HCPCS charge line to one or more ICD-10-CM diagnosis pointers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChargeLineLink {
    pub cpt_or_hcpcs_code: String,
    pub icd10_pointers: Vec<DiagnosisPointer>,
    pub unit_charge: MoneyCents,
}

impl ChargeLineLink {
    /// Validates that at least one diagnosis pointer links the procedure code.
    pub fn validate(&self) -> Result<(), BillingDomainError> {
        if self.cpt_or_hcpcs_code.trim().is_empty() || self.icd10_pointers.is_empty() {
            return Err(BillingDomainError::UnlinkedDiagnosisPointer);
        }
        Ok(())
    }
}

/// Framework-agnostic repository contract for Whole Account Review and charge lines.
pub trait BillingAccountRepository: Send + Sync {
    /// Checks whether a billing account exists strictly inside the caller's tenant boundary.
    fn account_exists(
        &self,
        tenant_id: TenantId,
        account_id: BillingAccountId,
    ) -> Result<bool, BillingDomainError>;
}

/// Matchable domain errors for `his-billing`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum BillingDomainError {
    #[error("missing or invalid tenant context")]
    InvalidTenantContext,
    #[error("invalid billing account identifier")]
    InvalidAccountId,
    #[error("charge amount cannot be negative")]
    NegativeChargeAmount,
    #[error("monetary ledger arithmetic overflow")]
    LedgerOverflow,
    #[error("diagnosis pointer must be within 1..=12")]
    InvalidDiagnosisPointer,
    #[error("CPT/HCPCS charge line requires at least one ICD-10-CM diagnosis pointer")]
    UnlinkedDiagnosisPointer,
    #[error("billing persistence unavailable")]
    PersistenceUnavailable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_cents_uses_checked_integer_arithmetic() {
        let a = MoneyCents::non_negative(12_500).expect("cents");
        let b = MoneyCents::non_negative(7_550).expect("cents");
        assert_eq!(a.checked_add(b).expect("sum").as_i64(), 20_050);
        assert_eq!(
            MoneyCents::non_negative(-1),
            Err(BillingDomainError::NegativeChargeAmount)
        );
    }

    #[test]
    fn diagnosis_pointer_bounds_and_charge_link_enforced() {
        assert_eq!(
            DiagnosisPointer::new(0),
            Err(BillingDomainError::InvalidDiagnosisPointer)
        );
        assert_eq!(
            DiagnosisPointer::new(13),
            Err(BillingDomainError::InvalidDiagnosisPointer)
        );
        let ptr = DiagnosisPointer::new(1).expect("pointer");

        let unlinked = ChargeLineLink {
            cpt_or_hcpcs_code: "99223".to_owned(),
            icd10_pointers: vec![],
            unit_charge: MoneyCents::non_negative(25_000).expect("cents"),
        };
        assert_eq!(
            unlinked.validate(),
            Err(BillingDomainError::UnlinkedDiagnosisPointer)
        );

        let linked = ChargeLineLink {
            icd10_pointers: vec![ptr],
            ..unlinked
        };
        assert_eq!(linked.validate(), Ok(()));
    }
}
