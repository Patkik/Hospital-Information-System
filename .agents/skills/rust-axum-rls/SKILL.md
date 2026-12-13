---
name: rust-axum-rls
description: >-
  Implement backend domain modules, Axum 0.8 handlers, two-tier error handling
  (thiserror/anyhow), fail-closed PostgreSQL Row-Level Security (TenantTx), and
  KEK/DEK Envelope Encryption in the HIS Rust modular monolith.
---

# Skill: Rust Backend, Axum 0.8 & Fail-Closed PostgreSQL RLS

## When to Use
Load this skill before creating or modifying any crate under `his-core`, `his-bff`, `his-admin`, `his-admitting`, `his-charting`, `his-orders-mar`, `his-inventory`, `his-billing`, `his-interop`, or `his-server`.

## Phase 1: Crate & Module Boundaries (Check Before Coding)
1. **Verify Crate Layering:**
   - `domain/` — Pure Rust structs, value objects (e.g., `PhilHealthPin`, `Mrn`), repository traits (`async_trait` or RPITIT), and `thiserror` error enums. **No `axum`, `sqlx`, or `reqwest` imports.**
   - `infrastructure/` — `sqlx::PgPool` implementations using `TenantTx`, KMS KEK/DEK wrapping, and external HTTP clients.
   - `web/` — Axum 0.8 `Router<AppState>`, extractors (`State`, `Path`, `Json`, `Query`), and `IntoResponse` mapping.
2. **Enforce `#![forbid(unsafe_code)]`** at `src/lib.rs` and `src/main.rs`.
3. **Zero Cross-Module Joins:** Never write SQL referencing tables owned by another crate. Use public service traits or in-process domain events within the same `TenantTx`.

## Phase 2: Axum 0.8 & Two-Tier Error Rules
1. **Path Syntax:** Use `/{id}` (e.g., `.route("/patients/{patient_id}/flowsheets", post(record_flowsheet))`). Never use `/:id`.
2. **Extractor Debugging:** Annotate handlers with `#[axum::debug_handler]`.
3. **Errors:**
   - Domain/infra errors: `#[derive(thiserror::Error, Debug)]` with `#[from]` / `#[source]` so callers can match variants cleanly.
   - Route/binary boundary: Wrap unexpected failures with `anyhow::Context` and map to a safe HTTP JSON error (`status`, `code`, `request_id`)—never expose SQL strings or PHI in HTTP responses.

## Phase 3: Fail-Closed RLS (`TenantTx`) & Envelope Encryption
1. **Mandatory `TenantTx`:**
   - Every database read/write must begin a transaction and execute:
     `SELECT set_config('app.current_tenant_id', $1, true)`
   - Reject `Uuid::nil()` before opening a transaction.
2. **SQL Migration Checklist:**
   - Every new tenant-scoped table must include `tenant_id UUID NOT NULL REFERENCES tenants(id)`.
   - Must include `ALTER TABLE ... ENABLE ROW LEVEL SECURITY;` and `ALTER TABLE ... FORCE ROW LEVEL SECURITY;`.
   - Must create `CREATE POLICY tenant_isolation ON ... FOR ALL USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid) WITH CHECK (...);`.
3. **PHI Envelope Encryption:**
   - Generate a fresh 256-bit DEK locally per write.
   - Encrypt PHI with AES-256-GCM (or XChaCha20-Poly1305), wrap the DEK via the tenant's KMS KEK (`KmsProvider::wrap_dek`), store `{ciphertext, wrapped_dek}`, and call `.zeroize()` on the plaintext DEK.

## Phase 4: Verification Gate
Run and confirm all pass before emitting a Diff Artifact:
- `cargo fmt --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace` (include an RLS isolation test verifying Tenant A cannot read Tenant B rows and missing `app.current_tenant_id` returns 0 rows)
- `node .agents/hooks/sandbox-verify.mjs` (exit 0)
