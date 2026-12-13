# AGENTS.md — Hospital Management System (HIS) Engineering & Agent Governance

> **Scope:** Authoritative architectural rules, security invariants, Philippine PhilHealth compliance, Epic Hyperspace alignment, documentation-reading protocol, and non-bypassable verification gates for all human engineers and AI coding agents (Google Antigravity IDE) working in this repository.

---

## 0. Mandatory Documentation-First Protocol (Read Before Coding)
1. **Read the Relevant Specification Before Any Implementation:**
   - Agents **must** read the authoritative documentation for the subsystem they are modifying before writing code, migrations, or UI components. Never guess table names, OpenFGA relations, Axum routes, or PhilHealth field rules from memory.
   - **Authoritative Specifications Present in Repo (`docs/`):** Specs define **WHAT** to build; this `AGENTS.md` defines the non-negotiable **HOW**:
     - [Complete Master Documentation (27-page volume)](docs/his-complete-master-documentation.pdf)
     - [Setup & Architecture Blueprint](docs/his-complete-setup-blueprint.pdf)
     - [Complete Workflow, Features & 52 Subfeatures](docs/his-complete-workflow-features.pdf)
     - [Reference UI & Design Handoff](docs/his-ui-design-handoff.pdf)
     - [Patient Chart Workspace Mockup](docs/his_patient_chart_workspace_mockup.png)
     - [Reference OpenFGA ReBAC Model](docs/authz-model.fga) & [Reference OpenFGA Policy Tests](docs/authz-tests.fga.yaml)
     - [Reference PostgreSQL RLS Migration](docs/his-database-migrations.sql)
     - [Reference BFF Authz & TenantTx](docs/his-bff-authz-rls.rs)
   - **Pending v2 Specifications (not yet in repo; request from maintainers, never guess):**
     - `his-architecture-documentation-v2.pdf`
     - `his-database-documentation-v2.pdf`
     - `his-frontend-documentation-v2.pdf`
     - `his-roles-and-dashboards-v4.pdf`
     - `his-complete-workflow-features-v2.pdf`
2. **Load the Matching Skills (Workflow-Gate + Implementation):**
   - Load both applicable **Workflow-Gate Skills** and **Implementation Skills** before modifying a domain:
     - **Workflow-Gate Skills:**
       - [.agents/skills/his-module-scaffolder/SKILL.md](.agents/skills/his-module-scaffolder/SKILL.md) — 5-phase module scoping, domain/RLS/Axum/verification gates.
       - [.agents/skills/authz-modeler/SKILL.md](.agents/skills/authz-modeler/SKILL.md) — 4-phase OpenFGA ReBAC modeling, shift tuples, `contextualTuples` audit comments.
       - [.agents/skills/fhir-resource-mapper/SKILL.md](.agents/skills/fhir-resource-mapper/SKILL.md) — 4-phase FHIR R4 / US Core v6.1.0+ & SMART v2.2.0 compliance.
     - **Implementation Skills:**
       - [.agents/skills/rust-axum-rls/SKILL.md](.agents/skills/rust-axum-rls/SKILL.md) — Domain crate layout, Axum 0.8 `/{id}` routes, `TenantTx` fail-closed RLS, and KEK/DEK encryption.
       - [.agents/skills/openfga-bff-authz/SKILL.md](.agents/skills/openfga-bff-authz/SKILL.md) — OpenFGA `schema 1.1` tuples, shift-bound `Sign In`/`Sign Out`, segregated inventory alerts, and `his-bff` capability vectors.
       - [.agents/skills/philhealth-admin-staging/SKILL.md](.agents/skills/philhealth-admin-staging/SKILL.md) — `2-9-1` PIN/PEN, eCEWS, CF1–CF4, eCCSA, All Case Rates, YAKAP 2.0, and `sys_admin` `STAGED_MOCK`/`PILOT`/`LIVE` flags.
       - [.agents/skills/epic-frontend-tauri/SKILL.md](.agents/skills/epic-frontend-tauri/SKILL.md) — Tauri desktop, responsive tablet layouts, Epic Hyperspace reference vs. sample UI, and tab-isolated state.
3. **Reference Code & CI Gates:**
   - Check [Cargo.toml](Cargo.toml), [tenant_tx.rs](crates/his-core/src/infrastructure/tenant_tx.rs), [envelope.rs](crates/his-core/src/infrastructure/envelope.rs), [token_broker.rs](crates/his-core/src/infrastructure/token_broker.rs), `crates/his-bff/src/`, [his-database-migrations.sql](migrations/his-database-migrations.sql), [model.fga](authz/model.fga), [tests.fga.yaml](authz/tests.fga.yaml), and [ci.yml](.github/workflows/ci.yml) to align new code with existing patterns and CI checks.
   - `migrations/his-database-migrations.sql` and `authz/model.fga` are the canonical reconciled artifacts superseding minor snapshot deltas in `docs/` (`tenants.id`, `admin_module_registry.default_mode`, `active_shift_window` CEL conditions, and `and member from tenant` fail-closed isolation).
4. **Documentation-Code Synchronization:**
   - If implementation requirements reveal a gap or conflict with the documentation, document the discrepancy and update the corresponding specification before closing the task.
   - For external Epic FHIR R4 / SMART App Launch API details, consult `open-epic-mcp` (`https://mcp.open.epic.com`) strictly for public documentation—never transmit PHI.

---

## 1. Core Topology: Evolutionary Modular Monolith (Rust)
1. **Single Deployable Binary:** All backend domain crates compile into one Rust executable (`crates/his-server`). Do **not** introduce microservices, gRPC hops, or distributed sagas between internal hospital modules.
2. **Strict Crate & Schema Boundaries:**
   - Workspace crates: `his-core`, `his-bff`, `his-admin`, `his-admitting`, `his-charting`, `his-orders-mar`, `his-inventory`, `his-billing`, `his-interop`, `his-server`.
   - Each domain crate **must** follow the three-layer layout:
     - `domain/` — Framework-agnostic entities, repository traits, domain services, and `thiserror` enums. Zero Axum or `sqlx` imports.
     - `infrastructure/` — `sqlx` PostgreSQL repositories, KEK/DEK envelope encryption wrappers, and external HTTP/FHIR/PhilHealth clients.
     - `web/` — Axum 0.8 handlers, `Router` composition, and `IntoResponse` mapping.
   - **Forbidden:** Cross-module SQL `JOIN`s or direct reads/writes to another crate's private database tables. Cross-domain coordination must use public Rust service traits or in-process domain events inside a single PostgreSQL ACID transaction.

---

## 2. Rust & Axum 0.8 Coding Standards
1. **Memory & Numeric Safety:** Include `#![forbid(unsafe_code)]` at every crate root unless an explicit FFI/hardware crate documents an exception. Store financial/billing amounts in exact integer minor units (`i64` cents) or fixed decimal—never binary floats (`f32`/`f64`).
2. **Axum 0.8 Routing Syntax:** Always use `/{id}` (e.g., `/patients/{patient_id}/flowsheets`). **Never** use legacy `/:id` syntax.
3. **Handler Diagnostics:** Annotate complex handlers with `#[axum::debug_handler]` and share dependencies via compile-time checked `.with_state(AppState)`.
4. **Two-Tier Error Handling:**
   - **Domain / Library Crates:** Define concrete, matchable error enums with `#[derive(thiserror::Error, Debug)]`, `#[error(...)]`, and `#[from]` / `#[source]`.
   - **Application / Route Boundary:** Use `anyhow::Error` with `.context(...)` / `.with_context(...)` at binary entry points and top-level logging, mapping cleanly to `IntoResponse` without leaking internal stack traces or PHI to clients.

---

## 3. Multi-Tenant PostgreSQL & Cryptographic Isolation
1. **Fail-Closed Row-Level Security (RLS):**
   - Every clinical and operational table in `public` **must** have `tenant_id UUID NOT NULL REFERENCES public.tenants(id)`, `ENABLE ROW LEVEL SECURITY`, and `FORCE ROW LEVEL SECURITY` (`BYPASSRLS` disabled on application roles).
   - Every pooled database transaction **must** execute `SELECT set_config('app.current_tenant_id', $1, true)` via `TenantTx::begin(&pool, tenant_id)` before any query. Never query clinical tables on a raw `PgPool` outside `TenantTx`.
2. **Envelope Encryption (KEK / DEK):**
   - PHI payloads at rest must be encrypted with a fresh, per-operation AES-256 **Data Encryption Key (DEK)** wrapped by the tenant's KMS **Key Encryption Key (KEK)**.
   - Store `{ciphertext, wrapped_dek}` together and scrub plaintext DEKs from memory immediately using `zeroize::Zeroize`. Support BYOK and crypto-shredding (KEK revocation) without impacting other tenants.
   - Apply PhilHealth cipher-key wrapping for eClaims payloads to satisfy **RA 10173 (Data Privacy Act of 2012)** and **RA 8792 (e-Commerce Act)**.

---

## 4. Zero-Trust Identity, BFF & OpenFGA ReBAC
1. **Authentication:** Enforce **WebAuthn Passkeys** (`autocomplete="username webauthn"`) and **OAuth 2.1 + PKCE (`S256` only)** per **RFC 9700**. Implicit and ROPC grants are forbidden; `redirect_uri` must match exactly.
2. **Backend-for-Frontend (`his-bff`):**
   - Browser JavaScript and `localStorage` / `sessionStorage` must **never** store or read raw OAuth access or refresh tokens.
   - `his-bff` manages sessions via `__Host-his_sid` (`HttpOnly`, `Secure`, `SameSite=Strict`, `Path=/`) cookies and requires `X-Requested-With` on state-changing requests.
3. **OpenFGA `schema 1.1` Authorization:**
   - Never hardcode static global role checks (e.g., `if user.role == "nurse"`) in handlers or UI components.
   - Model permissions in `authz/model.fga` using **`schema 1.1`** across `user`, `tenant`, `ward`, `shift`, `patient_chart`, `order`, `mar_entry`, `inventory_item`, `philhealth_claim`, and `feature_flag`.
   - **Shift-Bound Access:** Nurse `Sign In` / `Sign Out` must transactionally write/delete shift tuples in OpenFGA (8h `28800s`, adjustable 12h `43200s`), using `HIGHER_CONSISTENCY` on Checks after Sign-Out.
   - **Segregated Inventory Alerts:** Pharmacy (`can_view_medication_expiry`) and Maintenance (`can_view_device_service`) permissions must remain strictly isolated.
   - **Capability-Driven UI:** `his-bff` evaluates OpenFGA checks and attaches `{can_view, can_edit, can_delete, can_share}` booleans to every API response.

---

## 5. Interoperability (SMART on FHIR v2.2.0 & PhilHealth PH)
1. **SMART on FHIR v2.2.0:**
   - Discover endpoints dynamically via `GET {iss}/.well-known/smart-configuration` (falling back to `/metadata` `CapabilityStatement`; never hardcode OAuth URLs).
   - Enforce `state` >= 122 bits entropy, PKCE `S256`, granular `.cruds` scopes, and `RS384`/`ES384` `private_key_jwt` with PostgreSQL `jti` replay guard (`smart_jti_replay`) for SMART Backend Services.
   - Route all token refreshes through the PostgreSQL single-flight broker (`SELECT ... FROM oauth_connections WHERE connection_id = $1 FOR UPDATE` + `token_version` CAS fencing), refreshing proactively at 75–85% TTL with jitter and revoking `family_id` on refresh-token reuse.
2. **Philippine PhilHealth & Admin Staged Rollout (`STAGED_MOCK` -> `PILOT` -> `LIVE`):**
   - **2-9-1 PIN & PEN:** Validate 12-digit PINs and Employer PENs in `NN-NNNNNNNNN-N` format.
   - **eCEWS & CF1–CF4:** Track eCEWS eligibility reference numbers (skipping manual PBEF when `"YES"`), generate CF4 XML (Parts I–VII), enforce the **60-day** local discharge filing deadline, split **All Case Rates (ICD-10 / RVS)** into **Health Facility Fee** vs. **Professional Fee**, and support **YAKAP API 2.0** (effective Jan 1, 2027).
   - **Mandatory Feature-Flag Guard:** Every PhilHealth integration and future Admin-managed function **must** check `tenant_feature_flags` (`his-admin`). New functions default to **`STAGED_MOCK`** (returning deterministic synthetic responses with zero external PHI transmission) until promoted to **`PILOT`** (`ecstest.philhealth.gov.ph:7220`) or **`LIVE`** by `sys_admin`.

---

## 6. Frontend, Tauri & Epic Hyperspace Alignment
1. **Sample UI vs. Real Epic Reference:** All generated UI mockups in `docs/` are **conceptual sample wireframes**, not literal replicas of **Epic Hyperspace / Hyperdrive** (which include the global menu bar, Red Epic Button `Alt`, `Chart Search` `Ctrl+Spacebar`, `Snapshot` tab, 4-pane `Patient List`, standalone `The Brain`, and companion apps `Haiku`, `Canto`, `Rover`, `MyChart`). Keep navigation, `Storyboard`, `Flowsheets`, `MAR`, and `Whole Account Review` aligned with Epic workflows; target Windows `.exe` via **Tauri** (Rust core for scanners/thermal printers + WebView2).
2. **Clinical Safety & Defensive UI Guardrails:**
   - Isolate multi-tab patient chart state in tab-scoped memory trees (never shared `localStorage`).
   - Enforce **3+1 patient verification** (Full Legal Name, Legal Sex, DOB, MRN/QR) and **never auto-select the first lookup row**.
   - Keep bedside MAR fields locked until **both** patient wristband and medication barcode are double-scanned; require line-by-line verification on Flowsheet Macros; note Sticky Notes are non-legal scratchpads.
   - Use **TALLman lettering**, pair every color-coded alert with text + icon, map 4xx/5xx to generic localized alerts (429 with retry countdown), and perform runtime SMART scope-diffing.

---

## 7. Agentic Development & Non-Bypassable Verification Gates
1. **Sandbox & External Tools:** Run gates in `his-agent-sandbox` via `node .agents/hooks/sandbox-verify.mjs` (read-only `/work` mount, zero host env/credentials, `--cap-drop ALL`). Use `open-epic-mcp` (`https://mcp.open.epic.com`) strictly for public FHIR documentation—**never** transmit PHI or log tokens/cookies/PHI.
2. **Protected Gate Files:** Agents are forbidden from modifying `.githooks/`, `.github/workflows/`, `.agents/hooks*`, `.agents/sandbox/`, or `.agents/.state/`. A `Stop` hook blocks turn completion until the working-tree fingerprint has a passing stamp. Never pass `--no-verify`.
3. **Mandatory Verification Gates:** Every change must pass:
   - `node .agents/hooks/sandbox-verify.mjs` (executes `pre-turn` inside `his-agent-sandbox`)
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace` (every behavioral change requires a test that fails if the change is reverted)
   - `fga model validate --file authz/model.fga`
   - `fga model test --tests authz/tests.fga.yaml`
   - **CI-only:** PostgreSQL migration + fail-closed `FORCE RLS` gate & Inferno `SMART App Launch STU2.2` conformance suite.

---

## 8. Delivery Phase Map (16-Week Blueprint)

| Phase | Timeline | Operational Milestones | Verification Gate | Status |
| :--- | :--- | :--- | :--- | :--- |
| **Phase 0: Startup** | Wks 1–2 | Cargo modular monolith, Axum 0.8, `TenantTx` RLS, Envelope KMS | Zero cross-module SQL; fail-closed RLS; clippy clean | Done (Skeleton) |
| **Phase 1: Agentic** | Wks 2–3 | Ephemeral Docker sandbox, `AGENTS.md`, 7 skills, `PreToolUse` + `Stop` hooks | Hooks block unverified turns; agents cannot edit gates | Done (Current) |
| **Phase 2: Zero-Trust** | Wks 4–6 | WebAuthn Passkeys, OAuth 2.1 PKCE `S256`, `his-bff` cookies, OpenFGA ReBAC | Zero tokens in JS; `.fga.yaml` shift & duty tests pass | **Next** |
| **Phase 3: Clinical** | Wks 7–12 | Admitting, Ward Roster, Storyboard, Chart Review, Flowsheets, MAR, Inventory, RCM | Line-by-line macro audit; double-scan locks MAR | Pending |
| **Phase 4: Interop** | Wks 13–16 | SMART v2.2.0 (`.cruds`), HL7 v2, CDS Hooks, FHIRcast, PhilHealth `PILOT`/`LIVE` | Inferno `(g)(10)` & SMART STU2.2 pass; Prod UAT | Pending |

---

## 9. Module Ownership Matrix (7 Workflow Stages + Platform Crates)
- **`his-core`:** `TenantTx`, KEK/DEK `EnvelopeCipher`, `SmartTokenBroker` (`FOR UPDATE` + `token_version` CAS).
- **`his-admin`:** `admin_module_registry`, `tenant_feature_flags` (`STAGED_MOCK`/`PILOT`/`LIVE`), `admin_feature_flag_audit`.
- **`his-bff` / `his-server`:** WebAuthn Passkeys, OAuth 2.1 BFF sessions (`__Host-his_sid`), OpenFGA capability vectors; `his-server` is the single deployable binary.
- **Stage 1 (Auth & Shift):** Auth/session/capabilities -> `his-bff`; Ward/unit roster, 8h/12h shift timer, patient `Sign In`/`Sign Out` -> `his-charting`.
- **Stage 2 (Registration & Admission):** Passwordless chart, MRN#/Account # (CSN), insurance/prior Dx, 3+1 verification, pre-charting, ADT navigators -> `his-admitting`.
- **Stage 3 (Clinical UI & Flowsheets):** Storyboard, 7 tabs, Chart Review sub-tabs, 12-interval flowsheets, macros, SmartTools, Synopsis/Spotlight, Nursing Handoff -> `his-charting`.
- **Stage 4 (Orders, Labs & Bedside MAR):** Catalogs, multi-department routing, lab lifecycle, thermal labels, MAR double-scan, EPCS, pumps, Sepsis OPA/DI, MedRec/AVS -> `his-orders-mar`.
- **Stage 5 (Segregated Inventory & Devices):** Segregated pharmacy stock/expiry + medical device QR/chip maintenance -> `his-inventory`.
- **Stage 6 (RCM & PhilHealth):** Automated charge capture, Whole Account Review, ICD-10-CM/CPT Diagnosis Pointer Linking, Case Rates/eClaims/eCCSA -> `his-billing`. (PhilHealth eCEWS -> `his-admitting`; CF4/MAR rollup -> `his-charting` + `his-orders-mar`; YAKAP -> `his-interop`; all gated via `his-admin`.)
- **Stage 7 (Interop & Reporting):** SMART v2.2.0, FHIR R4, HL7 v2, CDS Hooks, FHIRcast -> `his-interop`. **Clarity/Caboodle** reporting consumes in-process domain events only—never operational tables.
