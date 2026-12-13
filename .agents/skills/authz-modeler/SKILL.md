---
name: authz-modeler
description: Use when designing or changing OpenFGA ReBAC authorization models, protecting clinical endpoints, implementing 8-hour ward shift Sign-In/Sign-Out access, or attaching capability vectors in his-bff.
---

# OpenFGA ReBAC Authorization Modeler (4-Phase Pipeline)

Enforces OpenFGA schema 1.1 Relationship-Based Access Control (ReBAC), transactional shift-bound tuple lifecycle, and server-computed BFF capability vectors before any protected endpoint is written.

**Core Rule:** Complete Phases 0 through 3 in strict sequence before exposing any protected route. Hardcoded role checks are a **Class A Blocker**. Also load `openfga-bff-authz` alongside this skill.

---

## Phase 0 — Scoping & Class A Blocker Check

Before editing `authz/model.fga` or any route handler, document:
1. **Relationship Tuples:** Exact `(object, relation, subject)` tuples required (e.g., `(shift:icu-day-1, clinician, user:nurse_a)`).
2. **Stored vs. Computed Separation:** Explicitly separate persisted relations (`tenant`, `ward`, `active_shift`, `attending_physician`) from computed permissions (`can_view`, `can_edit`, `can_delete`, `can_share`).
3. **Contextual Tuples & Conditions:** Document runtime `contextualTuples` (e.g., ephemeral float coverage — every `contextualTuples` call site MUST carry a `// authz:contextual-tuples <reason>` comment auditable via grep) and CEL condition parameters (`active_shift_window` using `current_time`, `shift_start`, `shift_duration: 28800s` default 8-hour shift or `43200s` click-to-adjust 12-hour shift).
4. **Tenant Isolation Intersection:** Confirm every clinical permission intersects with `member from tenant` so cross-tenant access fails closed even under misconfigured shift tuples.
5. **Class A Blocker — STOP IMMEDIATELY IF:**
   - Any handler, service, or frontend component uses hardcoded role checks (`role == "nurse"`, `user.roles.contains("admin")`, `is_physician`) instead of OpenFGA ReBAC.
   - Any clinical mutation omits transactional synchronization with OpenFGA tuples.

---

## Phase 1 — Schema 1.1 & Transactional Tuple Lifecycle

- Update `authz/model.fga` (`schema 1.1`), modularizing with `fga.mod` as the model grows across clinical domains.
- Keep capability permission names uniform across clinical resource types: `can_view`, `can_edit`, `can_delete`, `can_share`.
- **Ward Sign-In / Sign-Out Transactional Pairing:**
  - **Sign-In:** Within the database transaction recording the shift start, enqueue/write the OpenFGA tuple `(user:<id>, clinician|prescriber, shift:<shift_id>)` with condition `active_shift_window(shift_start, shift_duration: 28800s | 43200s)` and fail closed if tuple write cannot be guaranteed.
  - **Sign-Out:** Transactionally close the shift AND delete `(user:<id>, clinician|prescriber, shift:<shift_id>)` immediately so access is revoked prior to the shift expiry ceiling, then use `HIGHER_CONSISTENCY` for subsequent OpenFGA `Check` calls.

---

## Phase 2 — BFF Capability Vector (`his-bff`)

- Query OpenFGA (`Check` / `BatchCheck` / `ListObjects`) exclusively inside `his-bff`, forwarding runtime `context` (`current_time`) and any verified `contextual_tuples` (marked with `// authz:contextual-tuples <reason>`).
- Attach the capability vector to every API response envelope:
  ```json
  {
    "data": { "...": "..." },
    "capabilities": {
      "can_view": true,
      "can_edit": true,
      "can_delete": false,
      "can_share": false
    }
  }
  ```
- Fail closed (`CapabilityVector::deny_all()`) on OpenFGA errors, missing sessions, or missing tenant context.
- Never ship authorization rules, role strings, or raw OAuth tokens to browser JavaScript.

---

## Phase 3 — Verification Gate (Non-Bypassable)

1. Add BOTH positive and negative assertions to `authz/tests.fga.yaml` proving:
   - **Sign-In Grant:** Clinician on an active 8-hour shift receives `can_view`/`can_edit` on assigned ward charts and MAR entries, while non-prescribers are denied `order#can_edit`.
   - **Window Expiry Denial:** Checking 1 second after `shift_start + 8h` (`28800s`) AND verifying extended 12-hour shifts (`shift_duration: 43200s`) allow access inside `[0, 12h)` and deny at `12h` automatically.
   - **Sign-Out Revocation:** Deleting the shift tuple revokes `can_view`/`can_edit` immediately even inside the shift window.
   - **Cross-Tenant & Cross-Ward Isolation:** Foreign-tenant or other-ward users receive `false` across all capabilities.
   - **`list_objects` Scoping:** Returned objects match only authorized ward/tenant resources.
2. Run the OpenFGA and sandbox verification gates and confirm exit code `0`:
   ```sh
   fga model validate --file authz/model.fga
   fga model test --tests authz/tests.fga.yaml
   node .agents/hooks/sandbox-verify.mjs
   ```

---

## Red Flags (STOP Immediately)

| Rationalization | Hard Requirement |
| :--- | :--- |
| "Just check `if session.role == \"doctor\"` for the MVP." | **Class A Blocker.** Delete the role check and model it in `authz/model.fga`. |
| "Rely on the 8-hour expiry; skip deleting tuples on Sign-Out." | Forbidden. Sign-Out MUST explicitly delete shift tuples to revoke access immediately. |
| "Hide the Edit button in React based on job title." | Forbidden. Frontend renders strictly from `his-bff`'s OpenFGA capability vector. |
