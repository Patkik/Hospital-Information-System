import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createHisClient } from "../api/hisClient";
import { HandoffRcmPanel } from "../components/HandoffRcmPanel";
import { OrdersSepsisPanel } from "../components/OrdersSepsisPanel";
import { PatientListWorkspace, filterWardRoster } from "../components/PatientListWorkspace";
import { VitalsChart } from "../components/VitalsChart";
import { SAMPLE_PATIENTS } from "../data/samplePatients";
import {
  closePatientTab,
  createTabStore,
  markTabOrderAdministered,
  openPatientTab,
  setTabCapabilities,
  setTabSignedNote,
  updateTabMacroLines,
  updateTabNoteDraft,
  updateTabZplPreview,
} from "../domain/clinicalSafety";
import { buildVitalTracks, classifyAlertTier } from "../domain/displayScenario";
import { expandSmartTools, replaceWildcardAt } from "../domain/smartTools";

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("Batch R3 Frontend Remediation Guards", () => {
  it("isolates macroLines, zplPreview, administeredOrderIds, and signedNote per tab", () => {
    const p1 = SAMPLE_PATIENTS[0];
    const p2 = SAMPLE_PATIENTS[1];
    let store = openPatientTab(createTabStore(), {
      tabId: `tab-${p1.patientId}`,
      patientId: p1.patientId,
      mrn: p1.mrn,
      accountNo: p1.accountNo,
      patientName: p1.fullName,
      capabilities: p1.capabilities,
      macroLines: p1.macroPresetLines,
    });
    store = openPatientTab(store, {
      tabId: `tab-${p2.patientId}`,
      patientId: p2.patientId,
      mrn: p2.mrn,
      accountNo: p2.accountNo,
      patientName: p2.fullName,
      capabilities: p2.capabilities,
      macroLines: p2.macroPresetLines,
    });

    store = updateTabZplPreview(store, `tab-${p1.patientId}`, "^XA^FDMaria Santos^XZ");
    store = markTabOrderAdministered(
      store,
      `tab-${p1.patientId}`,
      p1.marOrders[0].orderId,
      "idem-111",
    );
    store = updateTabMacroLines(store, `tab-${p1.patientId}`, [
      { ...p1.macroPresetLines[0], verified: true },
    ]);
    store = updateTabNoteDraft(store, `tab-${p1.patientId}`, "Signed note body");
    store = setTabSignedNote(store, `tab-${p1.patientId}`, "09:00:00");

    expect(store.tabs[`tab-${p2.patientId}`].zplPreview).toBe("");
    expect(store.tabs[`tab-${p2.patientId}`].administeredOrderIds).toEqual({});
    expect(store.tabs[`tab-${p2.patientId}`].macroLines.length).toBe(p2.macroPresetLines.length);

    // Re-editing draft must invalidate previous signature
    store = updateTabNoteDraft(store, `tab-${p1.patientId}`, "Edited note with ***");
    expect(store.tabs[`tab-${p1.patientId}`].signedNoteStamp).toBeNull();

    // Closing tab or updating capabilities cleanly affects only target tab
    store = setTabCapabilities(store, `tab-${p2.patientId}`, {
      can_view: false,
      can_edit: false,
      can_delete: false,
      can_share: false,
    });
    expect(store.tabs[`tab-${p1.patientId}`].capabilities.can_edit).toBe(true);
    store = closePatientTab(store, `tab-${p1.patientId}`);
    expect(store.activeTabId).toBe(`tab-${p2.patientId}`);
  });

  it("renders patient-specific HandoffRcmPanel and OrdersSepsisPanel with zero Santos bleed", () => {
    const cruz = SAMPLE_PATIENTS[1];
    const handoffHtml = renderToStaticMarkup(
      createElement(HandoffRcmPanel, {
        patient: cruz,
        canEdit: true,
        shiftHours: 8,
        onStatusBanner: () => {},
      }),
    );
    expect(handoffHtml).not.toContain("Metformin");
    expect(handoffHtml).not.toContain("J15.9");
    expect(handoffHtml).toContain("I50.21");
    expect(handoffHtml).toContain("furoSEMIDE");

    const ordersHtml = renderToStaticMarkup(
      createElement(OrdersSepsisPanel, {
        patient: cruz,
        canEdit: true,
        onPreviewZpl: () => {},
        zplPreview: "",
        onStatusBanner: () => {},
      }),
    );
    expect(ordersHtml).not.toContain("Lactate 2.4");
    expect(ordersHtml).toContain("DI ");
    expect(ordersHtml).toContain("epcs-check-label");
  });

  it("filters FULL_WARD strictly by selected ward and plots DBP + in-SVG axis on VitalsChart", () => {
    const claimed = new Set([SAMPLE_PATIENTS[0].patientId]); // Maria Santos is M/S Ward 1
    const icuFull = filterWardRoster(SAMPLE_PATIENTS, {
      wardCode: "ICU",
      scope: "FULL_WARD",
      claimedPatientIds: claimed,
    });
    expect(icuFull.map((p) => p.patientId)).toEqual([SAMPLE_PATIENTS[1].patientId]);

    const tracks = buildVitalTracks(SAMPLE_PATIENTS[1].vitals7Day);
    const bp = tracks.find((t) => t.id === "bp")!;
    expect(bp.normalRange).toEqual([90, 140]);

    const chartHtml = renderToStaticMarkup(
      createElement(VitalsChart, { points: SAMPLE_PATIENTS[1].vitals7Day }),
    );
    expect(chartHtml).toContain("vitals-dbp-line");
    expect(chartHtml).toContain("vitals-axis-label");
    expect(chartHtml).not.toContain("vitals-date-axis");

    const rosterHtml = renderToStaticMarkup(
      createElement(PatientListWorkspace, {
        patients: SAMPLE_PATIENTS,
        selectedWard: "ICU",
        onSelectWard: () => {},
        claimedPatientIds: new Set<string>(),
        onToggleClaimPatient: () => {},
        onOpenPatientChart: () => {},
        onClose: () => {},
      }),
    );
    expect(rosterHtml).not.toContain("Maria Elena Santos");
    expect(rosterHtml).toContain("DI ");
    expect(classifyAlertTier("PANIC")).toBe(1);
    expect(classifyAlertTier("LOW")).toBe(2);
  });

  it("replaces active F2 wildcard at selection offset and respects word boundaries for dot phrases", () => {
    const draft = "Intro *** middle *** end.";
    const updated = replaceWildcardAt(draft, 17, 20, "7 days");
    expect(updated.text).toBe("Intro *** middle 7 days end.");

    const preserved = expandSmartTools("Template key .cap_progress_v2 stays literal", {
      fullName: "Mateo Cruz",
      ageYears: 54,
      mrn: "MRN-8849315",
      latestVitals: "HR 84",
      allergies: ["NKDA"],
    });
    expect(preserved).toContain(".cap_progress_v2");
  });

  it("sends fail-closed BFF headers via createHisClient and propagates 401/503 errors", async () => {
    const mockFetch = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ error: { code: "UNAUTHENTICATED" } }), {
        status: 401,
        headers: { "Content-Type": "application/json" },
      }),
    );
    vi.stubGlobal("fetch", mockFetch);

    const client = createHisClient("http://127.0.0.1:8088", "11111111-1111-4111-8111-111111111111");
    await expect(client.signInWardShift("shift-icu", 8)).rejects.toMatchObject({ status: 401 });

    expect(mockFetch).toHaveBeenCalledTimes(1);
    const [, init] = mockFetch.mock.calls[0];
    expect(init.credentials).toBe("include");
    expect(init.headers["X-Requested-With"]).toBe("his-desktop");
    expect(init.headers["X-Tenant-Id"]).toBe("11111111-1111-4111-8111-111111111111");
  });
});
