//! Framework-agnostic domain models, repository traits, and PhilHealth Case Rates/CF4 logic for `his-billing`.

use chrono::NaiveDate;
use his_admin::domain::RolloutState;
use his_core::domain::philhealth::{PhilHealthPin, format_philhealth_date};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Local PhilHealth discharge filing deadline (60 calendar days).
pub const PHILHEALTH_FILING_DEADLINE_DAYS: i64 = 60;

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

    /// Returns the underlying UUID value.
    #[must_use]
    pub fn as_uuid(self) -> Uuid {
        self.0
    }

    /// Constructs from a verified non-nil UUID.
    pub fn from_uuid(id: Uuid) -> Result<Self, BillingDomainError> {
        if id.is_nil() {
            return Err(BillingDomainError::InvalidTenantContext);
        }
        Ok(Self(id))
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

    /// Returns the underlying UUID value.
    #[must_use]
    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

/// Exact monetary value stored in integer minor units (cents/centavos). Never uses `f32`/`f64`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MoneyCents(i64);

impl MoneyCents {
    /// Creates a non-negative charge amount in integer minor units.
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

/// PhilHealth All Case Rates coding annex.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CaseRateCodeSystem {
    Icd10AnnexA,
    RvsAnnexB,
}

/// First or Second PhilHealth Case Rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CaseRateRank {
    First,
    Second,
}

/// PhilHealth All Case Rates benefit enforcing exact Health Facility vs Professional Fee split.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseRateBenefit {
    pub code_system: CaseRateCodeSystem,
    pub code: String,
    pub rank: CaseRateRank,
    pub total_benefit: MoneyCents,
    pub facility_fee: MoneyCents,
    pub professional_fee: MoneyCents,
}

impl CaseRateBenefit {
    /// Constructs a Case Rate benefit asserting `facility_fee + professional_fee == total_benefit`.
    pub fn new(
        code_system: CaseRateCodeSystem,
        code: impl Into<String>,
        rank: CaseRateRank,
        total_benefit: MoneyCents,
        facility_fee: MoneyCents,
        professional_fee: MoneyCents,
    ) -> Result<Self, BillingDomainError> {
        let code_str = code.into();
        if code_str.trim().is_empty() {
            return Err(BillingDomainError::InvalidCaseRateSplit);
        }
        let sum = facility_fee.checked_add(professional_fee)?;
        if sum != total_benefit {
            return Err(BillingDomainError::InvalidCaseRateSplit);
        }
        Ok(Self {
            code_system,
            code: code_str.trim().to_owned(),
            rank,
            total_benefit,
            facility_fee,
            professional_fee,
        })
    }
}

/// Outcome of the PhilHealth 60-day local discharge filing deadline check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilingSlaStatus {
    WithinWindow { days_remaining: i64 },
    ExpiredOverdue { days_overdue: i64 },
}

/// Evaluates whether a PhilHealth claim is within the 60-day local discharge filing window.
pub fn evaluate_philhealth_60_day_sla(
    discharge_date: NaiveDate,
    filing_date: NaiveDate,
) -> Result<FilingSlaStatus, BillingDomainError> {
    let elapsed = (filing_date - discharge_date).num_days();
    if elapsed < 0 {
        return Err(BillingDomainError::FilingBeforeDischarge);
    }
    if elapsed <= PHILHEALTH_FILING_DEADLINE_DAYS {
        Ok(FilingSlaStatus::WithinWindow {
            days_remaining: PHILHEALTH_FILING_DEADLINE_DAYS - elapsed,
        })
    } else {
        Ok(FilingSlaStatus::ExpiredOverdue {
            days_overdue: elapsed - PHILHEALTH_FILING_DEADLINE_DAYS,
        })
    }
}

/// PhilHealth eCCSA upload validation codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EccsaValidationCode {
    Ecav1_1,
    Ecav1_2,
}

impl EccsaValidationCode {
    /// Parses supported eCCSA validation codes (`ECAV_1_1`, `ECAV_1_2`).
    pub fn parse(raw: &str) -> Result<Self, BillingDomainError> {
        match raw.trim() {
            "ECAV_1_1" => Ok(Self::Ecav1_1),
            "ECAV_1_2" => Ok(Self::Ecav1_2),
            _ => Err(BillingDomainError::InvalidEccsaCode),
        }
    }

    /// Returns canonical eCCSA code string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ecav1_1 => "ECAV_1_1",
            Self::Ecav1_2 => "ECAV_1_2",
        }
    }
}

/// Payload used to render deterministic PhilHealth CF4 XML in `STAGED_MOCK` mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cf4StagedClaimPayload {
    pub pin: PhilHealthPin,
    pub discharge_date: NaiveDate,
    pub chief_complaint: String,
    pub admitting_diagnosis: String,
    pub discharge_diagnosis: String,
    pub drug_summary: Option<String>,
    pub rollout_state: RolloutState,
}

/// Renders synthetic CF4 XML (Parts I–VII) strictly under `STAGED_MOCK` with zero outbound calls.
/// Enforces `"drugs and medicines not required"` (never `"N/A"`) when no drugs are listed.
pub fn render_cf4_staged_mock_xml(
    payload: &Cf4StagedClaimPayload,
) -> Result<String, BillingDomainError> {
    if payload.rollout_state != RolloutState::StagedMock {
        return Err(BillingDomainError::ExternalPhilHealthNotWired);
    }
    let drugs_text = match payload.drug_summary.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() && !s.eq_ignore_ascii_case("N/A") => s,
        Some(s) if s.eq_ignore_ascii_case("N/A") => {
            return Err(BillingDomainError::ForbiddenNaDrugText);
        }
        _ => "drugs and medicines not required",
    };

    Ok(format!(
        "<CF4 mode=\"STAGED_MOCK\"><PART_I pin=\"{}\" discharge=\"{}\"/><PART_II chief_complaint=\"{}\" admitting_dx=\"{}\" discharge_dx=\"{}\"/><PART_III/><PART_IV/><PART_V/><PART_VI drugs=\"{}\"/><PART_VII/></CF4>",
        payload.pin.as_str(),
        format_philhealth_date(payload.discharge_date),
        payload.chief_complaint.trim(),
        payload.admitting_diagnosis.trim(),
        payload.discharge_diagnosis.trim(),
        drugs_text
    ))
}

/// Automated charge capture line linked to Whole Account Review (exact integer minor units).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChargeCaptureLine {
    pub source_event: String,
    pub cpt_code: String,
    pub modifier_2digit: Option<String>,
    pub icd10_pointers: Vec<String>,
    pub amount_cents: i64,
}

/// Validates ICD-10-CM <-> CPT/HCPCS diagnosis pointer links and optional 2-digit CPT modifier.
pub fn validate_diagnosis_pointer_links(
    cpt_code: &str,
    modifier_2digit: Option<&str>,
    icd10_pointers: &[String],
) -> Result<(), BillingDomainError> {
    if cpt_code.trim().is_empty()
        || icd10_pointers.is_empty()
        || icd10_pointers.iter().any(|c| c.trim().is_empty())
    {
        return Err(BillingDomainError::UnlinkedDiagnosisPointer);
    }
    if let Some(m) = modifier_2digit {
        let trimmed = m.trim();
        if trimmed.len() != 2 || !trimmed.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(BillingDomainError::InvalidCptModifier);
        }
    }
    Ok(())
}

/// Framework-agnostic repository contract for Whole Account Review and charge lines.
#[async_trait::async_trait]
pub trait BillingAccountRepository: Send + Sync {
    /// Checks whether a billing account exists strictly inside the caller's tenant boundary.
    async fn account_exists(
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
    #[error("CPT modifier must be exactly 2 alphanumeric characters")]
    InvalidCptModifier,
    #[error("facility_fee + professional_fee must equal total_benefit")]
    InvalidCaseRateSplit,
    #[error("claim filing date cannot precede discharge date")]
    FilingBeforeDischarge,
    #[error("unsupported PhilHealth eCCSA validation code")]
    InvalidEccsaCode,
    #[error("CF4 drug field must use 'drugs and medicines not required' instead of 'N/A'")]
    ForbiddenNaDrugText,
    #[error("PhilHealth PILOT/LIVE submission transport is not wired")]
    ExternalPhilHealthNotWired,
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

    #[test]
    fn case_rates_and_cf4_splits_facility_and_pf_fees_in_exact_cents() {
        let ok = CaseRateBenefit::new(
            CaseRateCodeSystem::Icd10AnnexA,
            "J15.9",
            CaseRateRank::First,
            MoneyCents::non_negative(1_950_000).expect("total"),
            MoneyCents::non_negative(1_365_000).expect("facility"),
            MoneyCents::non_negative(585_000).expect("pf"),
        );
        assert!(ok.is_ok());

        let mismatch = CaseRateBenefit::new(
            CaseRateCodeSystem::RvsAnnexB,
            "44950",
            CaseRateRank::Second,
            MoneyCents::non_negative(1_000_000).expect("total"),
            MoneyCents::non_negative(700_000).expect("facility"),
            MoneyCents::non_negative(200_000).expect("pf"),
        );
        assert_eq!(mismatch, Err(BillingDomainError::InvalidCaseRateSplit));
    }

    #[test]
    fn case_rates_and_cf4_enforces_60_day_discharge_filing_deadline() {
        let discharge = NaiveDate::from_ymd_opt(2026, 10, 1).expect("date");
        let day_60 = NaiveDate::from_ymd_opt(2026, 11, 30).expect("date");
        let day_61 = NaiveDate::from_ymd_opt(2026, 12, 1).expect("date");

        assert_eq!(
            evaluate_philhealth_60_day_sla(discharge, day_60),
            Ok(FilingSlaStatus::WithinWindow { days_remaining: 0 })
        );
        assert_eq!(
            evaluate_philhealth_60_day_sla(discharge, day_61),
            Ok(FilingSlaStatus::ExpiredOverdue { days_overdue: 1 })
        );
    }

    #[test]
    fn case_rates_and_cf4_staged_mock_emits_cf4_xml_without_external_calls() {
        let pin = PhilHealthPin::parse("12-345678901-2").expect("pin");
        let xml = render_cf4_staged_mock_xml(&Cf4StagedClaimPayload {
            pin,
            discharge_date: NaiveDate::from_ymd_opt(2026, 12, 9).expect("date"),
            chief_complaint: "Fever and productive cough".to_owned(),
            admitting_diagnosis: "J15.9".to_owned(),
            discharge_diagnosis: "J15.9".to_owned(),
            drug_summary: None,
            rollout_state: RolloutState::StagedMock,
        })
        .expect("cf4 xml");
        assert!(xml.contains("mode=\"STAGED_MOCK\""));
        assert!(xml.contains("discharge=\"12-09-2026\""));
        assert!(xml.contains("drugs and medicines not required"));
        assert!(!xml.contains("N/A"));
    }

    #[test]
    fn case_rates_and_cf4_validates_eccsa_codes_and_zero_na_drugs() {
        assert_eq!(
            EccsaValidationCode::parse("ECAV_1_1"),
            Ok(EccsaValidationCode::Ecav1_1)
        );
        assert_eq!(
            EccsaValidationCode::parse("ECAV_1_2"),
            Ok(EccsaValidationCode::Ecav1_2)
        );
        assert_eq!(
            EccsaValidationCode::parse("ECAV_9_9"),
            Err(BillingDomainError::InvalidEccsaCode)
        );

        let pin = PhilHealthPin::parse("12-345678901-2").expect("pin");
        let na_err = render_cf4_staged_mock_xml(&Cf4StagedClaimPayload {
            pin,
            discharge_date: NaiveDate::from_ymd_opt(2026, 12, 9).expect("date"),
            chief_complaint: "Checkup".to_owned(),
            admitting_diagnosis: "Z00.00".to_owned(),
            discharge_diagnosis: "Z00.00".to_owned(),
            drug_summary: Some("N/A".to_owned()),
            rollout_state: RolloutState::StagedMock,
        });
        assert_eq!(na_err, Err(BillingDomainError::ForbiddenNaDrugText));
    }

    #[test]
    fn diagnosis_pointer_linking_rejects_empty_icd10_or_invalid_modifier() {
        assert!(validate_diagnosis_pointer_links("99223", Some("25"), &[]).is_err());
        assert!(validate_diagnosis_pointer_links("99223", Some("259"), &["J15.9".into()]).is_err());
        assert!(validate_diagnosis_pointer_links("99223", Some("25"), &["J15.9".into()]).is_ok());
    }
}
