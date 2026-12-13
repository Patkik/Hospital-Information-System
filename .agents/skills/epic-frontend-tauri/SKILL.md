---
name: epic-frontend-tauri
description: >-
  Build the Epic-aligned HIS frontend for PC/Desktop (Tauri .exe), Tablet
  Landscape, and Tablet Portrait with multi-tab memory isolation, color-blind-safe
  badges, Storyboard, Flowsheets, Double-Scan MAR, and Sample vs. Real Epic clarity.
---

# Skill: Epic-Aligned Frontend, Tauri & Multi-Device UI

## When to Use
Load this skill when building or modifying UI components, Tauri desktop wrappers, keyboard shortcuts, or role dashboards across Web, Tablet, and Windows `.exe`.

## Phase 1: Real Epic Hyperspace vs. Sample UI Alignment
1. **Clarify Wireframe Scope:** Our generated UI mockups are **conceptual sample wireframes**, not literal pixel replicas of Epic Hyperspace/Hyperdrive.
2. **Real Epic Reference Elements to Honor:**
   - **Global Shell:** Top menu bar, Red Epic Button (`Alt`), and upper-right **`Chart Search`** (`Ctrl+Spacebar`).
   - **Patient Chart:** Persistent left **Storyboard** (Allergies first, Code Status, Vitals/BMI, Problems, Care Team), **`Snapshot`** overview, **`Chart Review`**, **`Notes`** (`SmartTexts`, `SmartPhrases` `.dot`, `SmartLists`, `SmartLinks`, `F2` wildcard jump), **`Orders`**, **`Flowsheets`**, and **`MAR`**.
   - **Nursing & Rounds:** Dedicated **`The Brain`** 12-hour task timeline, **4-pane Patient List** (Directory, List, Report, Radar), **Handoff**, and **Sticky Notes** (Yellow = personal, Blue = specialty/team).
   - **Companion Surfaces:** Desktop (`Hyperspace`/`Hyperdrive` → our `Tauri .exe`), Mobile/Tablet Rounds (`Haiku`/`Canto` → Tablet Landscape), Bedside Scanning (`Rover` → Tablet Portrait Double-Scan MAR), and Patient Portal (`MyChart` / `MyChart Bedside`).

## Phase 2: Mandatory UI Safety & Guardrails
1. **Multi-Tab PHI Isolation:** Store active patient chart state in **tab-scoped memory trees** (never shared `localStorage` or global singletons) so opening multiple patient tabs in Hyperdrive or Tauri never cross-contaminates writes.
2. **Zero Client-Side Tokens:** Never read or store OAuth tokens in browser JS. Authenticate solely via `his-bff` `HttpOnly` cookies.
3. **Capability-Driven Controls:** Render or disable buttons solely from `response.capabilities` (`can_view`, `can_edit`, `can_delete`, `can_share`).
4. **Color-Blind Accessibility:** Never convey clinical status (overdue meds, sepsis OPA, abnormal vitals, allergy alerts) by color alone—always pair color with an explicit icon and text label.
5. **Clinical Safety Locks:**
   - **Flowsheets:** Support `1min`–`24Hr` intervals, `Now (n)`, `F6 Comment`, and **Flowsheet Macros** with mandatory line-by-line clinician verification before save.
   - **Bedside MAR:** Keep the `Administer Dose` action locked until **both** the patient wristband and medication barcode are scanned.
   - **3-Point Verification:** Display Full Legal Name, DOB, and MRN# prominently on every chart header and specimen label preview.

## Phase 3: Verification Gate
- Verify keyboard shortcuts (`Ctrl+Spacebar` Chart Search, `F2` SmartList jump, `F6` Flowsheet comment) work without conflicting with browser/Tauri defaults.
- Verify multi-tab isolation test: opening Patient A in Tab 1 and Patient B in Tab 2 cannot submit Patient A's form to Patient B's `patient_id`.
- Verify `STAGED_MOCK` badge renders clearly on PhilHealth panels when `rollout_state == "STAGED_MOCK"`.
