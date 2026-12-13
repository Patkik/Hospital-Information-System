---
name: openfga-bff-authz
description: >-
  Model and verify OpenFGA schema 1.1 ReBAC policies, implement shift-bound
  Sign In/Sign Out tuples, enforce segregated inventory alerts, and emit
  capability vectors from his-bff with zero browser token exposure.
---

# Skill: Zero-Trust BFF & OpenFGA `schema 1.1` Authorization

## When to Use
Load this skill when modifying authentication, session cookies, `his-bff`, `authz/model.fga`, `authz/tests.fga.yaml`, or adding new clinical/operational permissions.

## Phase 1: Zero-Trust Session & BFF Rules
1. **No Tokens in Browser JS:** Browser/Tauri JS must never hold OAuth access tokens or refresh tokens (`localStorage` and `sessionStorage` are forbidden for auth).
2. **Cookie Contract:** `his-bff` issues `__Host-his_sid` with `HttpOnly`, `Secure`, `SameSite=Strict`, `Path=/`.
3. **CSRF Protection:** State-changing requests (`POST`, `PUT`, `PATCH`, `DELETE`) through `his-bff` must validate `X-Requested-With` (or CSRF token) and origin.
4. **Passkeys & OAuth 2.1:** Staff authentication uses WebAuthn Passkeys (`autocomplete="username webauthn"`) and OAuth 2.1 Authorization Code + PKCE (`S256` only) per RFC 9700.

## Phase 2: OpenFGA `schema 1.1` Modeling Rules
1. **Always use `schema 1.1`** at the top of `authz/model.fga`. Never use legacy `schema 1.0` syntax.
2. **No Hardcoded Global Roles:** Never check `role == "nurse"` in Rust handlers or UI code. Model relationships across:
   - `user`, `tenant`, `ward`, `shift`, `patient_chart`, `mar_entry`, `inventory_item`, `philhealth_claim`, `feature_flag`.
3. **Clinical & Operational Invariants:**
   - **Shift-Bound Nursing:** `Sign In` writes `(user:<id>, clinician, shift:<id>)` with condition `active_shift_window` (8h `28800s`, click-to-adjust 12h `43200s`); `Sign Out` deletes it and subsequent Checks use `HIGHER_CONSISTENCY`. `patient_chart` edit derives from `ward_clinician`, `attending_physician`, or `care_team_override`.
   - **Bedside MAR Double-Scan:** `mar_entry#can_administer` requires `ward_clinician` (via chart) AND `double_scan_verified_by`.
   - **Segregated Inventory Alerts:** `inventory_item#can_view_medication_expiry` is restricted to `pharmacist`; `inventory_item#can_view_device_service` is restricted to `maintenance_tech`.
   - **PhilHealth Separation of Duties:** `can_verify_ecews` (Admitting), `can_edit_cf4` (Provider), `can_submit_eclaims` (Billing), `can_archive_csf` (Medical Records).
   - **Admin Feature Flags:** Only `tenant#sys_admin` holds `feature_flag#can_toggle`.

## Phase 3: Capability-Driven UI Payloads
1. Every domain GET response proxied by `his-bff` must attach:
   ```json
   "capabilities": {
     "can_view": true,
     "can_edit": true,
     "can_delete": false,
     "can_share": false
   }
   ```
2. Frontend components bind disabled/hidden states exclusively to `capabilities.*` booleans.

## Phase 4: Verification Gate
- Run `fga model validate --file authz/model.fga`
- Run `fga model test --tests authz/tests.fga.yaml`
- Run `node .agents/hooks/sandbox-verify.mjs` (exit 0)
- Add negative-path tests for every new relation (e.g., Pharmacist denied device service alerts; Nurse denied chart after `Sign Out`).
