---
name: philhealth-admin-staging
description: >-
  Implement Philippine PhilHealth integrations (eCEWS, CF1-CF4, eCCSA, All Case
  Rates, YAKAP 2.0) and future Admin-managed functions behind the sys_admin
  tenant_feature_flags rollout gate (STAGED_MOCK -> PILOT -> LIVE).
---

# Skill: PhilHealth PH Integration & Admin Staged Rollout

## When to Use
Load this skill when building or extending PhilHealth workflows (`his-admitting`, `his-charting`, `his-orders-mar`, `his-billing`, `his-interop`) or registering any new Admin-toggleable capability in `his-admin`.

## Phase 1: Mandatory Admin Feature-Flag Gate
1. **Default to `STAGED_MOCK`:** Every PhilHealth adapter and future Admin-controlled function **must** first register in `admin_module_registry` and resolve `tenant_feature_flags.rollout_state` for the current `tenant_id`.
2. **Rollout States:**
   - `STAGED_MOCK` (Default): UI renders in staged mode; backend returns deterministic synthetic responses (e.g., mock eCEWS `"YES"` + tracking ref) and logs **zero** external network calls or PHI transmission.
   - `PILOT`: Routes to PhilHealth test endpoints (e.g., `https://ecstest.philhealth.gov.ph:7220/eden/ws/storage/upload`) with cipher-key encryption.
   - `LIVE`: Routes to accredited production endpoints for certified HCIs.
3. **Authorization:** Only `sys_admin` (`feature_flag#can_toggle`) may change `rollout_state` or register new staged functions; all changes write an immutable audit log.

## Phase 2: PhilHealth Data & Workflow Standards
1. **Identifiers & Formats:**
   - **PIN (12-digit)** and **PEN (12-digit):** Validate `^\d{2}-\d{9}-\d$` (`2-9-1` format).
   - **PAN:** Validate institutional (`H########`, `A########`, etc.) and professional (`NNNN-NNNNNNN-N`) formats.
   - **Dates/Times:** Format as `MM-DD-YYYY` and 12-hour `HH:MM AM/PM` in CF1–CF4 payloads.
2. **eCEWS Eligibility (Admitting):**
   - On `"YES"` + `ecews_tracking_ref`, suppress manual PBEF attachment. On `"NO"`, require supporting eligibility documents.
3. **CF4 Clinical Summary & MAR Rollup (Providers / Nurses):**
   - Map `Chief Complaint`, `Admitting Diagnosis`, `Discharge Diagnosis`, `HPI`, `Past Medical/OB-GYN History`, `ROS`, `Physical Exam` (including BP for ≥3 yrs, height cm, weight kg), `Course in the Ward`, and `MAR` generic drug costs (`unit_cost * qty`, or `"drugs and medicines not required"`—never `"N/A"`).
4. **All Case Rates & eCCSA (Billing):**
   - Lookup ICD-10 (Annex A) and RVS (Annex B) for `1st` and `2nd` Case Rates, splitting **Health Facility Fee** and **Professional Fee** shares.
   - Track the **60-day** post-discharge filing deadline and capture eCCSA upload validation codes (`ECAV_1_1`, `ECAV_1_2`).
5. **YAKAP API 2.0 (Primary Care):**
   - Support `KONSULTA`, `GAMOT`, `LABORATORYO`, and `SCREEN` with PCU transaction numbers and 3-tranche capitation readiness (transitioning off legacy eKonsulta by Dec 31, 2026 / Jan 1, 2027).
6. **Statutory Compliance:** Enforce **RA 10173 (Data Privacy Act of 2012)** and **RA 8792 (e-Commerce Act)** cipher-key encryption.

## Phase 3: Verification Gate
- Unit test `2-9-1` PIN/PEN validation, Case Rate Facility/PF split arithmetic, and 60-day SLA calculation.
- Integration test confirming `STAGED_MOCK` never invokes external HTTP clients and `PILOT`/`LIVE` transitions require `sys_admin` OpenFGA check.
- Run `node .agents/hooks/sandbox-verify.mjs` (exit 0).
