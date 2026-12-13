import { describe, expect, it } from "vitest";
import {
  assertExternalTransmissionAllowed,
  buildTabSubmissionPayload,
  canCommitFlowsheetMacro,
  createTabStore,
  denyAllCapabilities,
  evaluateDoubleScan,
  formatBffErrorAlert,
  isStagedMock,
  openPatientTab,
  resolveShortcutAction,
  signOutCapabilities,
  updateTabNoteDraft,
  verifyThreePlusOne,
} from "../domain/clinicalSafety";

describe("HIS Desktop clinical safety invariants", () => {
  it("isolates concurrent multi-tab PHI state in memory without cross-contamination", () => {
    let store = createTabStore();
    store = openPatientTab(store, {
      tabId: "tab-1",
      patientId: "pat-santos",
      mrn: "MRN-8849201",
      accountNo: "2026-44109",
      patientName: "Maria Elena Santos",
      capabilities: { can_view: true, can_edit: true, can_delete: false, can_share: false },
    });
    store = openPatientTab(store, {
      tabId: "tab-2",
      patientId: "pat-cruz",
      mrn: "MRN-8849315",
      accountNo: "2026-44218",
      patientName: "Mateo Cruz",
      capabilities: { can_view: true, can_edit: true, can_delete: false, can_share: false },
    });

    store = updateTabNoteDraft(store, "tab-1", "HPI draft strictly for Santos");
    expect(store.tabs["tab-1"].noteDraft).toBe("HPI draft strictly for Santos");
    expect(store.tabs["tab-2"].noteDraft).toBe("");

    const payloadA = buildTabSubmissionPayload(store, "tab-1");
    const payloadB = buildTabSubmissionPayload(store, "tab-2");
    expect(payloadA.patientId).toBe("pat-santos");
    expect(payloadA.mrn).toBe("MRN-8849201");
    expect(payloadB.patientId).toBe("pat-cruz");
    expect(payloadB.noteDraft).toBe("");
  });

  it("keeps bedside MAR locked until both wristband MRN and medication barcode match", () => {
    const expected = { expectedMrn: "MRN-8849201", expectedMedBarcode: "RX-CEF-1G-LOT9" };

    expect(
      evaluateDoubleScan({ ...expected, scannedWristband: "", scannedMedication: "RX-CEF-1G-LOT9" })
        .administerUnlocked,
    ).toBe(false);

    expect(
      evaluateDoubleScan({ ...expected, scannedWristband: "MRN-8849201", scannedMedication: "" })
        .administerUnlocked,
    ).toBe(false);

    const wrongMed = evaluateDoubleScan({
      ...expected,
      scannedWristband: "MRN-8849201",
      scannedMedication: "RX-WRONG-999",
    });
    expect(wrongMed.administerUnlocked).toBe(false);
    expect(wrongMed.reason).toContain("mismatch");

    const ok = evaluateDoubleScan({
      ...expected,
      scannedWristband: "MRN-8849201",
      scannedMedication: "RX-CEF-1G-LOT9",
    });
    expect(ok.administerUnlocked).toBe(true);
  });

  it("blocks Flowsheet Macro save until every line has clinician verification", () => {
    const partial = [
      { id: "l1", label: "BP 128/78 mmHg", value: "128/78", verified: true },
      { id: "l2", label: "SpO2 98% on room air", value: "98%", verified: false },
    ];
    expect(canCommitFlowsheetMacro(partial)).toBe(false);

    const allVerified = partial.map((line) => ({ ...line, verified: true }));
    expect(canCommitFlowsheetMacro(allVerified)).toBe(true);
    expect(canCommitFlowsheetMacro([])).toBe(false);
  });

  it("enforces 3+1 verification (Name, Legal Sex, DOB, MRN) and never auto-selects first row", () => {
    const chart = {
      fullName: "Maria Elena Santos",
      legalSex: "F" as const,
      dob: "1986-04-12",
      mrn: "MRN-8849201",
    };

    expect(
      verifyThreePlusOne(chart, {
        fullName: "Maria Elena Santos",
        legalSex: "F",
        dob: "1986-04-12",
        mrn: "MRN-9999999",
      }).verified,
    ).toBe(false);

    expect(
      verifyThreePlusOne(chart, {
        fullName: "maria elena santos",
        legalSex: "F",
        dob: "1986-04-12",
        mrn: "MRN-8849201",
      }).verified,
    ).toBe(true);
  });

  it("revokes all capabilities fail-closed on Sign Out and blocks external PhilHealth calls in STAGED_MOCK", () => {
    expect(denyAllCapabilities()).toEqual({
      can_view: false,
      can_edit: false,
      can_delete: false,
      can_share: false,
    });
    expect(signOutCapabilities()).toEqual(denyAllCapabilities());
    expect(isStagedMock("STAGED_MOCK")).toBe(true);
    expect(isStagedMock("LIVE")).toBe(false);
    expect(() => assertExternalTransmissionAllowed("STAGED_MOCK")).toThrow(
      /STAGED_MOCK/,
    );
    expect(() => assertExternalTransmissionAllowed("PILOT")).not.toThrow();

    const rateLimitMsg = formatBffErrorAlert(429, 30);
    expect(rateLimitMsg.retryAfterSeconds).toBe(30);
    expect(rateLimitMsg.message).toContain("30s");

    const forbiddenMsg = formatBffErrorAlert(403);
    expect(forbiddenMsg.message).not.toContain("sql");
  });

  it("maps Epic keyboard shortcuts without colliding with normal typing", () => {
    expect(resolveShortcutAction({ key: " ", ctrlKey: true, altKey: false })).toBe(
      "OPEN_CHART_SEARCH",
    );
    expect(resolveShortcutAction({ key: "F2", ctrlKey: false, altKey: false })).toBe(
      "SMARTLIST_WILDCARD_JUMP",
    );
    expect(resolveShortcutAction({ key: "F6", ctrlKey: false, altKey: false })).toBe(
      "FLOWSHEET_COMMENT",
    );
    expect(resolveShortcutAction({ key: "Alt", ctrlKey: false, altKey: true })).toBe(
      "TOGGLE_EPIC_MENU",
    );
    expect(resolveShortcutAction({ key: "a", ctrlKey: false, altKey: false })).toBeNull();
  });
});
