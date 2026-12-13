---
name: his-module-scaffolder
description: Use when creating a new HIS clinical module or extending an existing bounded-context crate under crates/ with domain models, PostgreSQL RLS migrations, Axum 0.8 routes, or verification tests.
---

# HIS Module Scaffolder (5-Phase Pipeline)

Enforces strict Evolutionary Modular Monolith boundaries, fail-closed PostgreSQL RLS, Axum 0.8 routing, two-tier error handling, and real verification for every clinical module change.

**Core Rule:** Execute Phases 0 through 4 strictly in order. Never write code before completing Phase 0, and stop immediately on any Class A blocker. Also load `rust-axum-rls` alongside this skill; use `his_core::infrastructure::tenant_tx::TenantTx` for all PostgreSQL transactions.

---

## Phase 0 — Scoping Gate (Mandatory Before Any Code)

Produce a concise scoping record containing all six items before editing files:
1. **Bounded Context:** Exact crate under `crates/` and single clinical responsibility.
2. **Owned PostgreSQL Tables:** Public-schema tables (`tenant_id UUID NOT NULL REFERENCES tenants(id)`) owned exclusively by this crate.
3. **Cross-Module Interfaces:** Public Rust traits/DTOs or in-process domain events consumed or emitted (ZERO direct cross-module SQL joins or foreign-schema reads).
4. **Clinical Hardware & UI Touchpoints:** Explicitly note required clinical ergonomics anchored to the design handoff screens (`Screen A: Ward Login & Shift List`, `Screen B: Persistent Left Storyboard`, `Screen C: 7-Tab Chart Header`, `Screen D1–D5: Chart Review`, `Screen E: Flowsheet Grid`):
   - QR / barcode wristband and unit-dose scanners
   - Tablet clinical rounding layouts (Fitts's Law touch targets >= 44x44px)
   - Thermal label printer payload formats (ZPL / structured label DTOs)
   - Color-blind-safe status encoding (WCAG 2.2 AA contrast + icon/text redundancy, never color alone)
5. **Class A Blocker Check — STOP IMMEDIATELY IF:**
   - Any requirement asks to bypass `tenant_id` Row-Level Security, query via a superuser/BYPASSRLS role, or perform a direct SQL join into another module's private tables.
   - Any protected clinical route lacks an OpenFGA ReBAC model (invoke `authz-modeler` first).
6. **Spec Trace:** Cite the relevant `docs/` stage/feature rows and the owning crate from the `AGENTS.md` module ownership matrix.

---

## Phase 1 — Domain Models & `thiserror` Errors (`src/domain/`)

- Keep `src/domain/` 100% framework-agnostic (ZERO `axum`, `sqlx`, `http`, or transport imports).
- Enforce `#![forbid(unsafe_code)]` at the crate root.
- Define validated value objects (`TenantId`, clinical identifiers, exact integer minor units `i64` for money—never `f32`/`f64`).
- Define repository traits requiring `TenantId` on every query and mutation.
- Define matchable `#[derive(Debug, thiserror::Error)]` enums for all domain failure modes.
- Write failing unit tests for domain invariants before implementing domain logic (TDD).

---

## Phase 2 — Infrastructure, Migrations & Fail-Closed RLS (`src/infrastructure/`)

- Add SQL migrations scoped strictly to the module's owned schema (`migrations/<module>/...`).
- Every table MUST include `tenant_id UUID NOT NULL` and fail-closed RLS:
  ```sql
  ALTER TABLE <schema>.<table> ENABLE ROW LEVEL SECURITY;
  ALTER TABLE <schema>.<table> FORCE ROW LEVEL SECURITY;
  CREATE POLICY tenant_isolation ON <schema>.<table>
    USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
  ```
- Bind `app.current_tenant_id` via parameterized `SELECT set_config('app.current_tenant_id', $1::text, true)` inside every transaction using the `NOSUPERUSER NOBYPASSRLS` application role (`his_app`).
- Use parameterized queries exclusively (zero SQL string interpolation), DB-backed `UNIQUE` idempotency keys on state-mutating writes, and Envelope Encryption (`tenant_id` AAD) for sensitive PHI columns.

---

## Phase 3 — Axum 0.8 Routes & BFF Capability Vectors (`src/web/`)

- Mount nested routes under `/api/v1/{module}/...` using **Axum 0.8 brace syntax (`/{id}`, `/{*path}`)** — NEVER `/:id`.
- Write plain `async fn` handlers with type-safe extractors (`State`, `Json`, `Path`, `Query`) and `#[axum::debug_handler]`.
- Wrap domain errors at the route boundary with `anyhow::Context` (`.context(...)`) and convert via `AppError(anyhow::Error)` implementing `IntoResponse` returning structured JSON envelopes (never leaking SQL errors, stack traces, or PHI).
- Ensure `his-bff` attaches OpenFGA-backed `CapabilityVector { can_view, can_edit, can_delete, can_share }` to every clinical response—never evaluate authorization in frontend JS.

---

## Phase 4 — Verification Gate (Non-Bypassable)

1. Add `tower::ServiceExt::oneshot` HTTP tests covering happy paths, malformed IDs, missing/invalid tenant headers, and authorization denial.
2. Add real PostgreSQL RLS isolation tests asserting that queries without `app.current_tenant_id` or under Tenant B return zero rows from Tenant A.
3. Verify every test fails when the behavior under test is reverted.
4. Run all verification commands and assert exit code `0` with zero warnings:
   ```sh
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   node .agents/hooks/sandbox-verify.mjs
   ```

---

## Red Flags (STOP Immediately)

| Rationalization | Hard Requirement |
| :--- | :--- |
| "Just join `admitting.patients` from `his-billing` for speed." | Forbidden. Call `his-admitting`'s public interface or subscribe to domain events. |
| "Skip `FORCE ROW LEVEL SECURITY` in local dev." | Forbidden. Dev uses non-superuser `his_app` (`NOBYPASSRLS`) with fail-closed RLS. |
| "Use `/:id` from an older Axum snippet." | Panics in Axum 0.8. Always use `/{id}`. |
| "Return `anyhow::Error` from a domain crate." | Forbidden. Domain crates use `thiserror` enums; `anyhow::Context` belongs at the `web/` / binary boundary. |
| "Return `err.to_string()` directly in HTTP 500." | Leaks internals/PHI. Map domain errors cleanly via `AppError` JSON envelopes. |
