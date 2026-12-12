# AGENTS.md — Hospital Information System (HIS) Global Agent Contract

This repository implements an Epic-modeled Hospital Information System (HIS) as an **Evolutionary Modular Monolith in Rust**. Every agent operating in this workspace MUST obey the non-negotiable invariants below.

---

## 1. Modular Monolith Discipline (Strict DDD Boundaries)
- **Single Deployable Process:** `crates/his-bff` is the sole deployable binary hosting the six clinical bounded contexts (`his-admitting`, `his-charting`, `his-orders-mar`, `his-inventory`, `his-billing`, `his-interop`).
- **Three-Layer Crate Layout:** Every crate under `crates/` MUST preserve:
  - `src/domain/` — framework-agnostic entities, value objects, repository traits, domain services, and `thiserror` error enums (ZERO `axum`, `sqlx`, or HTTP transport imports).
  - `src/infrastructure/` — PostgreSQL repositories with fail-closed `tenant_id` Row-Level Security (RLS), migrations scoped to the crate's owned schema, and Envelope Encryption (KEK/DEK) adapters.
  - `src/web/` — Axum 0.8 handlers, `anyhow` route-boundary context mapped to `IntoResponse`, and nested `Router` definitions.
- **Zero Cross-Module DB Access:** Cross-module communication MUST go exclusively through public Rust module interfaces or in-process domain events. Direct cross-module SQL joins, views, or private table reads/writes are strictly forbidden.
- **Memory & Numeric Safety:** Enforce `#![forbid(unsafe_code)]` at every crate root. Store all financial/billing values in exact integer minor units (`i64` cents) or fixed decimal—never binary floats (`f32`/`f64`).

## 2. Fail-Closed Multi-Tenancy & PHI Protection
- **PostgreSQL RLS Everywhere:** Every clinical, operational, and session table MUST enforce fail-closed PostgreSQL Row-Level Security keyed on `tenant_id`:
  - `ALTER TABLE <schema>.<table> ENABLE ROW LEVEL SECURITY;`
  - `ALTER TABLE <schema>.<table> FORCE ROW LEVEL SECURITY;`
  - Policies MUST evaluate `tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid` so missing or empty session settings evaluate to `NULL` and deny all rows.
  - Application database connections MUST use a `NOSUPERUSER NOBYPASSRLS` role (`his_app`) and bind `app.current_tenant_id` via parameterized `SELECT set_config('app.current_tenant_id', $1::text, true)` inside every transaction.
- **Envelope Encryption:** Sensitive PHI fields and session tokens at rest MUST use tenant-scoped Envelope Encryption (with `tenant_id` bound as AAD).
- **Zero PHI Leakage:** Never log `Authorization` headers, cookies, tokens, passkey credentials, or raw PHI. Never transmit PHI, patient names, MRNs, or live clinical records to `open-epic-mcp` (documentation lookup only).

## 3. Axum 0.8 Routing & Handlers
- **Path Parameter Syntax:** Always use Axum 0.8 brace syntax (`/{id}`, `/{*path}`). NEVER use legacy colon or wildcard syntax (`/:id`, `/*path`), which panics at router construction.
- **Handler Discipline:** Write plain `async fn` handlers with type-safe extractors (`State`, `Json`, `Path`, `Query`), compose cross-cutting concerns via Tower middleware layers, and annotate handlers with `#[axum::debug_handler]` when diagnosing trait-bound errors.

## 4. Two-Tier Error Handling
- **Domain/Library Tier (`thiserror`):** Every `domain/` module defines strongly-typed, matchable `#[derive(thiserror::Error)]` enums representing domain failure modes.
- **Application/Route Tier (`anyhow`):** `web/` handlers attach operational context via `anyhow::Context` (`.context(...)`) and return `Result<_, AppError>` where `AppError(anyhow::Error)` implements `axum::response::IntoResponse`, downcasting known domain errors to structured JSON `4xx` envelopes and hiding internal details behind generic `500` responses.

## 5. Zero-Trust Security & Capability-Driven UI
- **BFF Token Isolation:** Browser JavaScript MUST NEVER touch raw OAuth 2.1 access/refresh tokens. All OAuth 2.1 (PKCE `S256`) + WebAuthn Passkeys flows and encrypted `__Host-` `HttpOnly; Secure; SameSite=Lax` cookie sessions live strictly in `his-bff`.
- **OpenFGA ReBAC Only:** Never write hardcoded role checks (`if user.role == "nurse"`, `is_admin`, etc.) in handlers or frontend code. `his-bff` MUST query OpenFGA (`authz/model.fga`, schema 1.1) and attach a capability vector (`can_view`, `can_edit`, `can_delete`, `can_share`) to every response. Frontend UI components render actions purely from that capability vector.

## 6. Mandatory Phase-Gated Workspace Skills
Activate the matching skill BEFORE designing or editing code in its domain:
- Clinical module creation or extension -> `.agents/skills/his-module-scaffolder/SKILL.md`
- Authorization schema, ward shifts, or protected endpoints -> `.agents/skills/authz-modeler/SKILL.md`
- FHIR R4, SMART App Launch v2.2.0, HL7 v2, CDS Hooks, FHIRcast -> `.agents/skills/fhir-resource-mapper/SKILL.md`

## 7. Non-Bypassable Verification Gates
- **Protected Gate Files:** Agents MUST NOT modify `.githooks/`, `.github/workflows/`, or `.agents/hooks.json` (enforced by `PreToolUse` hook, read-only permissions, `.github/CODEOWNERS`, and CI).
- **Revert-Sensitive Testing:** Every behavior change requires an automated test (unit, `tower::ServiceExt::oneshot`, PostgreSQL RLS assertion, or `.fga.yaml` test) that fails when the change is reverted.
- **No Self-Reported Success:** Never claim completion without fresh exit-code-0 output from real tools:
  1. `cargo fmt --all -- --check`
  2. `cargo clippy --workspace --all-targets -- -D warnings`
  3. `cargo test --workspace`
  4. `fga model validate --file authz/model.fga`
  5. `fga model test --tests authz/tests.fga.yaml`
- **No Hook Bypasses:** Never pass `--no-verify` to `git commit` or `git push`.
