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

    /// Returns the underlying UUID value.
    #[must_use]
    pub fn as_uuid(self) -> Uuid {
        self.0
    }

    /// Constructs from a verified non-nil UUID.
    pub fn from_uuid(id: Uuid) -> Result<Self, OrdersMarDomainError> {
        if id.is_nil() {
            return Err(OrdersMarDomainError::InvalidTenantContext);
        }
        Ok(Self(id))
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

    /// Returns the underlying UUID value.
    #[must_use]
    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

/// Target hospital department for automated multi-department order routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OrderDepartment {
    Nursing,
    PharmacyAds,
    LabBeaker,
    ImagingRadiant,
    Dietary,
}

/// Strict Lab Order-to-Result state machine (`OrderPlaced -> SpecimenCollected -> StickerLabelPrinted -> LabProcessing -> Resulted`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LabSpecimenStatus {
    OrderPlaced,
    SpecimenCollected,
    StickerLabelPrinted,
    LabProcessing,
    Resulted,
}

impl LabSpecimenStatus {
    /// Advances strictly one state forward; rejects skipped or backwards transitions.
    pub fn advance_to(self, next: Self) -> Result<Self, OrdersMarDomainError> {
        let valid = matches!(
            (self, next),
            (Self::OrderPlaced, Self::SpecimenCollected)
                | (Self::SpecimenCollected, Self::StickerLabelPrinted)
                | (Self::StickerLabelPrinted, Self::LabProcessing)
                | (Self::LabProcessing, Self::Resulted)
        );
        if !valid {
            return Err(OrdersMarDomainError::InvalidLabStateTransition);
        }
        Ok(next)
    }
}

/// Thermal lab/specimen sticker label DTO (carries 3-point identity + specimen ID).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThermalLabelPayload {
    pub legal_name: String,
    pub dob_mm_dd_yyyy: String,
    pub mrn: String,
    pub specimen_id: String,
}

/// Controlled-substance EPCS signing decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EpcsDisposition {
    Approved,
    SecondSignNeeded,
}

/// EPCS verification requiring push MFA and routing non-DEA residents/APPs to attending cosign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EpcsPrescribeCheck {
    pub has_dea_number: bool,
    pub push_mfa_verified: bool,
}

impl EpcsPrescribeCheck {
    /// Evaluates EPCS authorization fail-closed.
    pub fn evaluate(self) -> Result<EpcsDisposition, OrdersMarDomainError> {
        if !self.push_mfa_verified {
            return Err(OrdersMarDomainError::EpcsPushMfaRequired);
        }
        if self.has_dea_number {
            Ok(EpcsDisposition::Approved)
        } else {
            Ok(EpcsDisposition::SecondSignNeeded)
        }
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

/// Single administered drug line for PhilHealth CF4 MAR cost rollup (integer minor units).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarDrugCostLine {
    pub generic_name: String,
    pub unit_cost_cents: i64,
    pub quantity: u32,
}

/// PhilHealth CF4 MAR cost rollup: exact cent total or `"drugs and medicines not required"` (never `"N/A"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarCf4CostRollup {
    DrugsAdministered {
        total_cost_cents: i64,
        line_count: usize,
    },
    NotRequired {
        cf4_text: &'static str,
    },
}

impl MarCf4CostRollup {
    /// Exact CF4 phrase mandated when no drugs/medicines were required.
    pub const NOT_REQUIRED_TEXT: &'static str = "drugs and medicines not required";

    /// Computes exact integer cent rollup for CF4 MAR section.
    pub fn compute(lines: &[MarDrugCostLine]) -> Result<Self, OrdersMarDomainError> {
        if lines.is_empty() {
            return Ok(Self::NotRequired {
                cf4_text: Self::NOT_REQUIRED_TEXT,
            });
        }
        let mut total_cost_cents = 0i64;
        for line in lines {
            if line.unit_cost_cents < 0 {
                return Err(OrdersMarDomainError::InvalidDrugCost);
            }
            let line_total = line
                .unit_cost_cents
                .checked_mul(i64::from(line.quantity))
                .ok_or(OrdersMarDomainError::DrugCostOverflow)?;
            total_cost_cents = total_cost_cents
                .checked_add(line_total)
                .ok_or(OrdersMarDomainError::DrugCostOverflow)?;
        }
        Ok(Self::DrugsAdministered {
            total_cost_cents,
            line_count: lines.len(),
        })
    }
}

/// Framework-agnostic repository contract for clinical orders and MAR entries.
#[async_trait::async_trait]
pub trait OrdersMarRepository: Send + Sync {
    /// Verifies order existence strictly inside the caller's tenant boundary.
    async fn order_exists(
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
    #[error("invalid lab specimen lifecycle state transition")]
    InvalidLabStateTransition,
    #[error("EPCS controlled substance order requires verified push MFA")]
    EpcsPushMfaRequired,
    #[error("drug unit cost cannot be negative")]
    InvalidDrugCost,
    #[error("drug cost rollup arithmetic overflow")]
    DrugCostOverflow,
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

    #[test]
    fn lab_lifecycle_epcs_and_mar_cf4_rollup_enforce_safety_rules() {
        assert_eq!(
            LabSpecimenStatus::OrderPlaced.advance_to(LabSpecimenStatus::Resulted),
            Err(OrdersMarDomainError::InvalidLabStateTransition)
        );
        let s = LabSpecimenStatus::OrderPlaced
            .advance_to(LabSpecimenStatus::SpecimenCollected)
            .expect("collected");
        assert_eq!(s, LabSpecimenStatus::SpecimenCollected);

        assert_eq!(
            EpcsPrescribeCheck {
                has_dea_number: true,
                push_mfa_verified: false,
            }
            .evaluate(),
            Err(OrdersMarDomainError::EpcsPushMfaRequired)
        );
        assert_eq!(
            EpcsPrescribeCheck {
                has_dea_number: false,
                push_mfa_verified: true,
            }
            .evaluate(),
            Ok(EpcsDisposition::SecondSignNeeded)
        );

        assert_eq!(
            MarCf4CostRollup::compute(&[]),
            Ok(MarCf4CostRollup::NotRequired {
                cf4_text: "drugs and medicines not required"
            })
        );
        let rollup = MarCf4CostRollup::compute(&[MarDrugCostLine {
            generic_name: "Ceftriaxone 1g".to_owned(),
            unit_cost_cents: 15_000,
            quantity: 3,
        }])
        .expect("rollup");
        assert_eq!(
            rollup,
            MarCf4CostRollup::DrugsAdministered {
                total_cost_cents: 45_000,
                line_count: 1
            }
        );
    }
}
