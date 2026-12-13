---
name: fhir-resource-mapper
description: Use when implementing HL7 FHIR R4 / US Core resource mappings, SMART App Launch v2.2.0 OAuth flows, HL7 v2 ADT/ORM/ORU/MDM bridges, CDS Hooks cards, or FHIRcast synchronization in his-interop.
---

# FHIR R4 & SMART App Launch v2.2.0 Mapper (4-Phase Pipeline)

Enforces HL7 FHIR R4 (`4.0.1`) / US Core profile fidelity, SMART App Launch v2.2.0 security hygiene, HL7 v2 write-bridge discipline, and Inferno STU2.2 verification.

**PHI Rule:** `open-epic-mcp` (`https://mcp.open.epic.com`) is strictly for public Epic on FHIR specification lookup. NEVER transmit PHI, MRNs, patient identifiers, or live clinical payloads to `open-epic-mcp`.

---

## Phase 0 — Scoping Gate

Before mapping any resource or OAuth endpoint, document:
1. **Operation Classification:**
   - **Read / Search:** USCDI / ONC `(g)(10)` baseline FHIR R4 REST APIs and async Bulk `Group/{id}/$export` NDJSON cohort exports.
   - **Write:** Explicit vendor write API (where supported) OR HL7 v2 bridge (`ADT` admitting/transfer/discharge, `ORM^O01` clinical orders, `ORU^R01` observations/results, `MDM^T02` scanned clinical documents, `DFT` charges, `ZPM` pharmacy, `SSU^U03` pathology) with idempotent consumers. Never assume generic FHIR `POST`/`PUT` write parity without verifying target EHR support.
2. **SMART v2.2.0 Launch Flow:** Specify exact flow:
   - **EHR Launch** (`iss` + `launch` token)
   - **Standalone Launch**
   - **Backend Services** (`client_credentials` + asymmetric `RS384`/`ES384` `private_key_jwt` verified via dynamic `jwks_uri`, ~5-min access tokens, no refresh tokens, PostgreSQL `jti` replay guard, zero shared client secrets)
3. **Strict SMART v2 Scope Grammar & Ordering:** Enforce `[patient|user|system]/[Resource|*].[cruds]?[param=value]` where interaction characters MUST appear in exact canonical `c`, `r`, `u`, `d`, `s` order with no duplicates (e.g., `patient/Observation.rs?category=vital-signs` is valid; `.sr`, `.dus`, or `.rr` MUST be rejected fail-closed).

---

## Phase 1 — FHIR R4 & Clinical Coding Mapping

- Target **FHIR R4 (`4.0.1`)** and **US Core v6.1.0+** profiles exclusively.
- **Dual CPT System Support:** Accept and map BOTH CPT coding system URIs identically:
  - URL: `http://www.ama-assn.org/go/cpt`
  - OID: `urn:oid:2.16.840.1.113883.6.12`
- **Flowsheets & Assessments:** Map non-vitals inpatient flowsheet rows using **Observation (Assessments)** (R4 / US Core Screening and Assessment `Observation`, never misclassified as `vital-signs`).
- **CDS Hooks Discipline:** Support `patient-view`, `order-select`, and `order-sign` with **single-action CDS Hooks suggestions** so every clinician-facing suggestion card represents one atomic, auditable clinical action (never bundling unrelated order/chart mutations into one ambiguous suggestion).
- **FHIRcast Sync:** Keep WebSocket event payloads (`Patient-open`, `ImagingStudy-open`) scoped to verified encounter/patient context within the active `tenant_id` boundary.

---

## Phase 2 — Dynamic Discovery & OAuth 2.1 / SMART Hygiene

- **Dynamic Discovery Only:** Serve and fetch `/.well-known/smart-configuration` dynamically (falling back to `/metadata` `CapabilityStatement` if `smart-configuration` is absent). NEVER hardcode `authorization_endpoint`, `token_endpoint`, or `jwks_uri`.
- **PKCE, Entropy & Revocation:** Enforce PKCE `S256` (`code_challenge_method=S256`; reject `plain`), cryptographic `state` with **`>= 122` bits of entropy** (e.g., >= 16 random bytes / 22+ base64url chars) bound to the encrypted BFF session, and RFC 7662 Token Introspection for fast revocation.
- **Silent Downscoping:** Never assume granted scopes equal requested scopes. Parse the token response's `scope` string, compute effective permissions, and degrade BFF capability flags gracefully when an EHR silently downscopes a grant.
- **Token Custody & Single-Flight Refresh:** Store all SMART access/refresh tokens encrypted inside `his-bff`—never expose tokens to browser JS. All OAuth/FHIR token refreshes MUST go through `his_core::infrastructure::token_broker::SmartTokenBroker` (`SELECT ... FOR UPDATE` + `token_version` CAS fencing).

---

## Phase 3 — Verification Gate (Non-Bypassable)

1. Run automated negative-path tests in `his-interop` proving fail-closed rejection of:
   - Missing, replayed, or mismatched `state` parameter (or `< 122`-bit entropy)
   - Mismatched PKCE `code_verifier` against `S256` `code_challenge`
   - Silently downscoped token responses (verifying ungranted resources/interactions remain denied)
   - Expired, wrong-`aud`, replayed-`jti`, or invalid-signature `private_key_jwt` assertions
   - Out-of-order SMART scopes (e.g., `.sr`, `.dus`, `.udc`)
2. Validate against the local **Inferno `(g)(10)` & SMART App Launch STU2.2** suites (`docker compose -f docker-compose.dev.yml up inferno-smart`, UI/API at `http://localhost:4567`).
3. Run workspace verification gates (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `node .agents/hooks/sandbox-verify.mjs`).

---

## Red Flags (STOP Immediately)

| Rationalization | Hard Requirement |
| :--- | :--- |
| "Hardcode Epic's sandbox OAuth URL for quick testing." | Forbidden. Always discover via `/.well-known/smart-configuration` (fallback `/metadata`). |
| "Accept CPT URL only; OID is legacy." | Forbidden. Support both `http://www.ama-assn.org/go/cpt` and `urn:oid:2.16.840.1.113883.6.12`. |
| "Paste a real de-identified chart into `open-epic-mcp` to debug mapping." | Forbidden. Zero PHI or real patient data may ever leave the boundary to `open-epic-mcp`. |
| "Accept `.dus` scope or unapproved FHIR writes for convenience." | Forbidden. Enforce strict `.cruds` ordering and verify vendor write API / HL7 v2 bridge approval. |
| "Bundle 3 order mutations into one CDS Hooks suggestion." | Forbidden. Enforce single-action CDS Hooks suggestions. |
