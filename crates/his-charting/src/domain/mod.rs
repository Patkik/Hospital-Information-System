//! Framework-agnostic domain models, repository traits, and errors for `his-charting`.

use chrono::{DateTime, Duration, Utc};
use his_admin::domain::RolloutState;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Standard inpatient clinical shift window: 8 hours (28,800 seconds).
pub const STANDARD_SHIFT_HOURS: i64 = 8;

/// Extended inpatient clinical shift window: 12 hours (43,200 seconds).
pub const EXTENDED_SHIFT_HOURS: i64 = 12;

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

    /// Returns the underlying UUID value.
    #[must_use]
    pub fn as_uuid(self) -> Uuid {
        self.0
    }

    /// Constructs from a verified non-nil UUID.
    pub fn from_uuid(id: Uuid) -> Result<Self, ChartingDomainError> {
        if id.is_nil() {
            return Err(ChartingDomainError::InvalidTenantContext);
        }
        Ok(Self(id))
    }
}

/// Hospital clinical units supported by the Ward & Unit switcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HospitalUnit {
    MedSurge1,
    MedSurge2,
    MedSurge3,
    Icu,
    Ob,
    Or,
}

/// Roster filtering mode (Full Ward vs My Own Patient List).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RosterScope {
    FullWard,
    MyOwnList,
}

/// Top-level 7 Epic-aligned patient chart navigation tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChartTab {
    ChartReview,
    Flowsheet,
    Mar,
    Notes,
    ResultReview,
    AdmitDischarge,
    Orders,
}

/// 12 clinical flowsheet time-interval columns (`1min` to `24Hr`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FlowsheetInterval {
    Min1,
    Min5,
    Min10,
    Min15,
    Min30,
    Hr1,
    Hr2,
    Hr4,
    Hr6,
    Hr8,
    Hr12,
    Hr24,
}

/// Single line inside a one-click Flowsheet Macro requiring explicit clinician sign-off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowsheetMacroLine {
    pub field: String,
    pub value: String,
    pub clinician_verified: bool,
}

/// Batch submission for Flowsheet Macros; rejects save if ANY line is unverified.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowsheetMacroSubmission {
    pub interval: FlowsheetInterval,
    pub lines: Vec<FlowsheetMacroLine>,
}

impl FlowsheetMacroSubmission {
    /// Enforces mandatory line-by-line clinician verification before persisting.
    pub fn validate(&self) -> Result<(), ChartingDomainError> {
        if self.lines.is_empty() || self.lines.iter().any(|l| !l.clinician_verified) {
            return Err(ChartingDomainError::MacroLineVerificationRequired);
        }
        Ok(())
    }
}

/// Non-legal clinical scratchpad sticky note (Yellow = personal, Blue = specialty/team).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StickyNoteKind {
    YellowPersonal,
    BlueSpecialty,
}

/// Scratchpad note explicitly flagged `is_legal_record = false`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickyNote {
    pub kind: StickyNoteKind,
    pub body: String,
    pub is_legal_record: bool,
}

impl StickyNote {
    /// Constructs a scratchpad Sticky Note guaranteed not to be part of the legal medical record.
    #[must_use]
    pub fn new(kind: StickyNoteKind, body: impl Into<String>) -> Self {
        Self {
            kind,
            body: body.into(),
            is_legal_record: false,
        }
    }
}

/// PhilHealth CF4 clinical summary domain model (defaults to `STAGED_MOCK`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cf4ClinicalSummary {
    pub chief_complaint: String,
    pub admitting_diagnosis: String,
    pub discharge_diagnosis: String,
    pub hpi: String,
    pub history: String,
    pub ros: String,
    pub patient_age_years: u8,
    pub bp_systolic_mmhg: Option<u16>,
    pub bp_diastolic_mmhg: Option<u16>,
    pub height_cm: u16,
    pub weight_kg: u16,
    pub course_in_ward: String,
    pub rollout_state: RolloutState,
}

impl Cf4ClinicalSummary {
    /// Validates mandatory CF4 clinical fields, including BP requirement for age >= 3 years.
    pub fn validate(&self) -> Result<(), ChartingDomainError> {
        let required = [
            &self.chief_complaint,
            &self.admitting_diagnosis,
            &self.discharge_diagnosis,
            &self.hpi,
            &self.course_in_ward,
        ];
        if required.iter().any(|s| s.trim().is_empty())
            || self.height_cm == 0
            || self.weight_kg == 0
        {
            return Err(ChartingDomainError::IncompleteCf4Summary);
        }
        if self.patient_age_years >= 3
            && (self.bp_systolic_mmhg.is_none() || self.bp_diastolic_mmhg.is_none())
        {
            return Err(ChartingDomainError::Cf4BloodPressureRequired);
        }
        Ok(())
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

    /// Returns the ward slug string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Shift Sign-In / Sign-Out intent pairing OpenFGA tuple mutation and consistency mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ShiftTransitionIntent {
    SignIn { duration_seconds: i64 },
    SignOut { require_higher_consistency: bool },
}

/// Enforced 8-hour (or 12-hour adjustable) ward shift assignment window paired with OpenFGA tuple lifecycle.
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

    /// Creates an exact 12-hour extended shift window (`43200s`) starting at `started_at`.
    #[must_use]
    pub fn twelve_hours_from(
        tenant_id: TenantId,
        ward_id: WardId,
        started_at: DateTime<Utc>,
    ) -> Self {
        Self {
            tenant_id,
            ward_id,
            started_at,
            ends_at: started_at + Duration::hours(EXTENDED_SHIFT_HOURS),
        }
    }

    /// Returns `true` iff `now` falls strictly inside `[started_at, ends_at)`.
    #[must_use]
    pub fn is_active_at(&self, now: DateTime<Utc>) -> bool {
        now >= self.started_at && now < self.ends_at
    }
}

/// Audited 12-hour nursing shift handoff replacing informal scratchpads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditedNursingHandoff {
    pub shift_hours: u8,
    pub latest_vitals_summary: String,
    pub active_labs_summary: String,
    pub ongoing_iv_infusions: Vec<String>,
    pub care_plan_goals: String,
}

/// Medication reconciliation disposition at discharge/transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MedRecDisposition {
    Pending,
    Continue,
    Modify,
    Discontinue,
    AutoDiscontinued,
}

/// Medication item evaluated during Post-Op & Discharge MedRec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DischargeMedRecItem {
    pub medication_name: String,
    pub is_inpatient_iv: bool,
    pub disposition: MedRecDisposition,
}

impl DischargeMedRecItem {
    #[must_use]
    pub fn pending_home(name: impl Into<String>) -> Self {
        Self {
            medication_name: name.into(),
            is_inpatient_iv: false,
            disposition: MedRecDisposition::Pending,
        }
    }

    #[must_use]
    pub fn home(name: impl Into<String>, disposition: MedRecDisposition) -> Self {
        Self {
            medication_name: name.into(),
            is_inpatient_iv: false,
            disposition,
        }
    }

    #[must_use]
    pub fn inpatient_iv(name: impl Into<String>) -> Self {
        Self {
            medication_name: name.into(),
            is_inpatient_iv: true,
            disposition: MedRecDisposition::AutoDiscontinued,
        }
    }
}

/// Finalized discharge MedRec summary receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DischargeMedRecReceipt {
    pub total_items: usize,
    pub auto_discontinued_count: usize,
}

/// Enforces complete medication reconciliation and auto-discontinues inpatient IVs at discharge.
#[derive(Debug, Clone, Copy)]
pub struct DischargeMedRec;

impl DischargeMedRec {
    pub fn finalize(
        items: &[DischargeMedRecItem],
    ) -> Result<DischargeMedRecReceipt, ChartingDomainError> {
        let mut auto_dc = 0usize;
        for item in items {
            if item.is_inpatient_iv {
                auto_dc += 1;
            } else if item.disposition == MedRecDisposition::Pending {
                return Err(ChartingDomainError::IncompleteMedRec);
            }
        }
        Ok(DischargeMedRecReceipt {
            total_items: items.len(),
            auto_discontinued_count: auto_dc,
        })
    }
}

/// Framework-agnostic repository contract for ward roster and shift persistence.
#[async_trait::async_trait]
pub trait WardShiftRepository: Send + Sync {
    /// Looks up an active shift window strictly within the caller's tenant boundary.
    async fn find_active_shift(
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
    #[error("all flowsheet macro lines require explicit clinician verification")]
    MacroLineVerificationRequired,
    #[error("CF4 summary is missing required clinical fields")]
    IncompleteCf4Summary,
    #[error("CF4 requires blood pressure for patients aged 3 years and above")]
    Cf4BloodPressureRequired,
    #[error("all home medications must have Continue, Modify, or Discontinue before discharge")]
    IncompleteMedRec,
    #[error("shift handoff hours must be 8 or 12")]
    InvalidShiftHours,
    #[error("charting persistence unavailable")]
    PersistenceUnavailable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_and_twelve_hour_shifts_expire_fail_closed_at_boundary() {
        let tenant = TenantId::parse("11111111-1111-4111-8111-111111111111").expect("tenant");
        let ward = WardId::parse("icu-1").expect("ward");
        let start = DateTime::parse_from_rfc3339("2026-06-01T07:00:00Z")
            .expect("start")
            .with_timezone(&Utc);
        let shift_8h = ShiftWindow::eight_hours_from(tenant, ward.clone(), start);
        assert!(shift_8h.is_active_at(start));
        assert!(shift_8h.is_active_at(start + Duration::hours(7) + Duration::minutes(59)));
        assert!(!shift_8h.is_active_at(start + Duration::hours(8)));

        let shift_12h = ShiftWindow::twelve_hours_from(tenant, ward, start);
        assert!(shift_12h.is_active_at(start + Duration::hours(11) + Duration::minutes(30)));
        assert!(!shift_12h.is_active_at(start + Duration::hours(12)));
    }

    #[test]
    fn flowsheet_macros_require_line_by_line_verification_and_sticky_notes_stay_non_legal() {
        let unverified = FlowsheetMacroSubmission {
            interval: FlowsheetInterval::Hr4,
            lines: vec![
                FlowsheetMacroLine {
                    field: "Neuro".to_owned(),
                    value: "Alert & oriented x4".to_owned(),
                    clinician_verified: true,
                },
                FlowsheetMacroLine {
                    field: "Respiratory".to_owned(),
                    value: "Clear bilaterally".to_owned(),
                    clinician_verified: false,
                },
            ],
        };
        assert_eq!(
            unverified.validate(),
            Err(ChartingDomainError::MacroLineVerificationRequired)
        );

        let note = StickyNote::new(StickyNoteKind::YellowPersonal, "Follow up BMP at 14:00");
        assert!(!note.is_legal_record);
    }

    #[test]
    fn cf4_requires_blood_pressure_for_age_three_and_above() {
        let summary = Cf4ClinicalSummary {
            chief_complaint: "Productive cough".to_owned(),
            admitting_diagnosis: "CAP".to_owned(),
            discharge_diagnosis: "CAP resolved".to_owned(),
            hpi: "3 days fever".to_owned(),
            history: "None".to_owned(),
            ros: "Positive cough".to_owned(),
            patient_age_years: 5,
            bp_systolic_mmhg: None,
            bp_diastolic_mmhg: None,
            height_cm: 110,
            weight_kg: 18,
            course_in_ward: "IV antibiotics completed".to_owned(),
            rollout_state: RolloutState::StagedMock,
        };
        assert_eq!(
            summary.validate(),
            Err(ChartingDomainError::Cf4BloodPressureRequired)
        );
    }

    #[test]
    fn discharge_medrec_blocks_undecided_meds_and_auto_discontinues_inpatient_iv() {
        let err =
            DischargeMedRec::finalize(&[DischargeMedRecItem::pending_home("Metformin 500mg")]);
        assert!(matches!(err, Err(ChartingDomainError::IncompleteMedRec)));

        let ok = DischargeMedRec::finalize(&[
            DischargeMedRecItem::home("Metformin 500mg", MedRecDisposition::Continue),
            DischargeMedRecItem::inpatient_iv("cefTRIAXone 1g IVPB"),
        ])
        .expect("finalizes cleanly");
        assert_eq!(ok.auto_discontinued_count, 1);
    }
}
