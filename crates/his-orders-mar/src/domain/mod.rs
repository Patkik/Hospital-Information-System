//! Framework-agnostic domain models, repository traits, and errors for `his-orders-mar`.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Strongly-typed tenant boundary identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TenantId(Uuid);

impl TenantId {
    /// Parses a non-nil tenant UUID.
    pub fn parse(raw: &str) -> Result<Self, OrdersMarDomainError> {
        let parsed =
            Uuid::parse_str(raw.trim()).map_err(|_| OrdersMarDomainError::InvalidTenantContext)?;
        if parsed.is_nil() {
            return Err(OrdersMarDomainError::InvalidTenantContext);
        }
        Ok(Self(parsed))
    }
}

/// Clinical order identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OrderId(Uuid);

impl OrderId {
    /// Parses a non-nil order UUID.
    pub fn parse(raw: &str) -> Result<Self, OrdersMarDomainError> {
        let parsed =
            Uuid::parse_str(raw.trim()).map_err(|_| OrdersMarDomainError::InvalidOrderId)?;
        if parsed.is_nil() {
            return Err(OrdersMarDomainError::InvalidOrderId);
        }
        Ok(Self(parsed))
    }
}

/// Five-Rights double-scan verification (patient wristband QR + medication barcode).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoubleScanVerification {
    pub expected_patient_token: String,
    pub scanned_wristband_token: String,
    pub expected_medication_ndc: String,
    pub scanned_medication_ndc: String,
}

impl DoubleScanVerification {
    /// Enforces exact patient wristband AND medication barcode match before MAR sign-off.
    pub fn verify(&self) -> Result<(), OrdersMarDomainError> {
        if self.expected_patient_token.is_empty()
            || self.scanned_wristband_token != self.expected_patient_token
        {
            return Err(OrdersMarDomainError::PatientWristbandMismatch);
        }
        if self.expected_medication_ndc.is_empty()
            || self.scanned_medication_ndc != self.expected_medication_ndc
        {
            return Err(OrdersMarDomainError::MedicationBarcodeMismatch);
        }
        Ok(())
    }
}

/// Framework-agnostic repository contract for clinical orders and MAR entries.
pub trait OrdersMarRepository: Send + Sync {
    /// Verifies order existence strictly inside the caller's tenant boundary.
    fn order_exists(
        &self,
        tenant_id: TenantId,
        order_id: OrderId,
    ) -> Result<bool, OrdersMarDomainError>;
}

/// Matchable domain errors for `his-orders-mar`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum OrdersMarDomainError {
    #[error("missing or invalid tenant context")]
    InvalidTenantContext,
    #[error("invalid clinical order identifier")]
    InvalidOrderId,
    #[error("scanned patient wristband does not match chart")]
    PatientWristbandMismatch,
    #[error("scanned medication barcode does not match active order")]
    MedicationBarcodeMismatch,
    #[error("orders/MAR persistence unavailable")]
    PersistenceUnavailable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_scan_rejects_mismatched_patient_or_medication() {
        let valid = DoubleScanVerification {
            expected_patient_token: "WRIST-991".to_owned(),
            scanned_wristband_token: "WRIST-991".to_owned(),
            expected_medication_ndc: "00069-0151-01".to_owned(),
            scanned_medication_ndc: "00069-0151-01".to_owned(),
        };
        assert_eq!(valid.verify(), Ok(()));

        let wrong_med = DoubleScanVerification {
            scanned_medication_ndc: "99999-0000-00".to_owned(),
            ..valid
        };
        assert_eq!(
            wrong_med.verify(),
            Err(OrdersMarDomainError::MedicationBarcodeMismatch)
        );
    }
}
