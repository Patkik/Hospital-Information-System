import { useEffect, useMemo, useRef, useState } from "react";
import { createHisClient } from "./api/hisClient";
import {
  DEFAULT_SMART_PHRASES,
  SMART_LIST_OPTIONS,
  canSignClinicalNote,
  expandSmartTools,
  findWildcardSpans,
  replaceWildcardAt,
} from "./domain/smartTools";
import { HandoffRcmPanel } from "./components/HandoffRcmPanel";
import { OrdersSepsisPanel } from "./components/OrdersSepsisPanel";
import {
  PatientListWorkspace,
  resolveCapabilitiesAfterSignOut,
} from "./components/PatientListWorkspace";
import { Storyboard } from "./components/Storyboard";
import { SpotlightBar, SynopsisTimeline, toggleSpotlightMetric } from "./components/SynopsisSpotlight";
import { TheBrainTimeline } from "./components/TheBrainTimeline";
import { VitalsChart } from "./components/VitalsChart";
import {
  FLOWSHEET_INTERVALS,
  HOSPITAL_WARDS,
  PHILHEALTH_STAGED_MODULES,
  SAMPLE_PATIENTS,
  type ChartReviewSubTab,
  type ChartTab,
  type FlowsheetSubTab,
  type SamplePatient,
} from "./data/samplePatients";
import {
  SCENARIO_METADATA,
  classifyAlertTier,
  filterClinicalAlerts,
  type DisplayScenario,
} from "./domain/displayScenario";
import {
  buildTabSubmissionPayload,
  canCommitFlowsheetMacro,
  closePatientTab,
  createTabStore,
  denyAllCapabilities,
  evaluateDoubleScan,
  isStagedMock,
  markTabOrderAdministered,
  openPatientTab,
  resolveShortcutAction,
  setTabCapabilities,
  setTabSignedNote,
  signOutCapabilities,
  updateTabFlowsheetComment,
  updateTabMacroLines,
  updateTabNoteDraft,
  updateTabStickyNotes,
  updateTabZplPreview,
  verifyThreePlusOne,
  type CapabilityVector,
  type TabStore,
} from "./domain/clinicalSafety";
import {
  fetchWorkstationStatus,
  renderThermalLabelPreview,
  verifyDoubleScanNative,
  type WorkstationStatus,
} from "./ipc/tauriBridge";

const CHART_TABS: ChartTab[] = [
  "Chart Review",
  "Flowsheet",
  "MAR",
  "Notes",
  "Result Review",
  "Admit/Discharge",
  "Orders",
];

const CHART_REVIEW_SUBTABS: ChartReviewSubTab[] = [
  "Summary",
  "Synopsis",
  "Encounter",
  "Note",
  "Procedure",
  "Labs",
  "Diagnostic Scans",
  "Media",
];

const FLOWSHEET_SUBTABS: FlowsheetSubTab[] = [
  "Vitals",
  "I&O",
  "Assessment",
  "Daily Cares",
  "Drains/Tubes/Wounds",
  "IV assessment",
];

function formatCentavosPhp(cents: number): string {
  return `PHP ${(cents / 100).toLocaleString("en-PH", {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  })}`;
}

function renderClinicalFlagBadge(flag: string) {
  const upper = flag.trim().toUpperCase();
  const tier = classifyAlertTier(upper);
  const badgeClass =
    tier === 1 ? "badge badge-alert" : tier === 2 ? "badge badge-warn" : "badge badge-info";
  const prefix =
    upper.includes("PANIC") || upper.includes("CRITICAL")
      ? "⛔"
      : upper.includes("LOW")
        ? "▼"
        : upper.includes("HIGH")
          ? "▲"
          : upper.includes("DUE")
            ? "◷"
            : "✓";
  return (
    <span className={badgeClass}>
      {prefix} {upper}
    </span>
  );
}

export function App() {
  const [displayScenario, setDisplayScenario] = useState<DisplayScenario>("daylight");
  const [abnormalOnlyAlerts, setAbnormalOnlyAlerts] = useState(false);
  const [selectedWard, setSelectedWard] = useState<SamplePatient["wardCode"]>("M/S Ward 1");
  const [shiftHours, setShiftHours] = useState<8 | 12>(8);
  const [signedInShift, setSignedInShift] = useState(true);
  const [liveBffMode, setLiveBffMode] = useState(false);
  const [claimedPatientIds, setClaimedPatientIds] = useState<Set<string>>(
    () => new Set([SAMPLE_PATIENTS[0].patientId]),
  );
  const [showWardRoster, setShowWardRoster] = useState(false);
  const [showTheBrain, setShowTheBrain] = useState(false);
  const [pinnedSpotlightIds, setPinnedSpotlightIds] = useState<string[]>(["wbc", "spo2"]);
  const [acknowledgedInBasketIds, setAcknowledgedInBasketIds] = useState<Set<string>>(
    () => new Set(),
  );
  const noteEditorRef = useRef<HTMLTextAreaElement | null>(null);
  const pendingWildcardJumpRef = useRef(false);
  const lastWildcardSelectionRef = useRef<{ start: number; end: number }>({ start: 0, end: 0 });
  const [showEpicMenu, setShowEpicMenu] = useState(false);
  const [showChartSearch, setShowChartSearch] = useState(false);
  const [chartSearchQuery, setChartSearchQuery] = useState("");
  const [showQrModal, setShowQrModal] = useState(false);

  const [tabStore, setTabStore] = useState<TabStore>(() =>
    openPatientTab(createTabStore(), {
      tabId: `tab-${SAMPLE_PATIENTS[0].patientId}`,
      patientId: SAMPLE_PATIENTS[0].patientId,
      mrn: SAMPLE_PATIENTS[0].mrn,
      accountNo: SAMPLE_PATIENTS[0].accountNo,
      patientName: SAMPLE_PATIENTS[0].fullName,
      capabilities: SAMPLE_PATIENTS[0].capabilities,
      macroLines: SAMPLE_PATIENTS[0].macroPresetLines,
    }),
  );

  const [activeChartTab, setActiveChartTab] = useState<ChartTab>("Chart Review");
  const [activeReviewSubTab, setActiveReviewSubTab] = useState<ChartReviewSubTab>("Summary");
  const [activeFlowsheetSubTab, setActiveFlowsheetSubTab] = useState<FlowsheetSubTab>("Vitals");
  const [activeInterval, setActiveInterval] = useState<(typeof FLOWSHEET_INTERVALS)[number]>("4Hr");
  const [nowColumnTimestamp, setNowColumnTimestamp] = useState<string | null>(null);

  const [scannedWristband, setScannedWristband] = useState("");
  const [scannedMedication, setScannedMedication] = useState("");
  const [selectedMarOrderId, setSelectedMarOrderId] = useState(
    SAMPLE_PATIENTS[0].marOrders[0].orderId,
  );
  const [statusBanner, setStatusBanner] = useState<string>(
    "Signed into active ward shift — zero-trust capabilities evaluated via his-bff.",
  );

  const [verifyTargetId, setVerifyTargetId] = useState<string>("");
  const [verifyName, setVerifyName] = useState("");
  const [verifySex, setVerifySex] = useState<"F" | "M">("F");
  const [verifyDob, setVerifyDob] = useState("");
  const [verifyMrn, setVerifyMrn] = useState("");
  const [workstation, setWorkstation] = useState<WorkstationStatus>({
    runtime: "browser",
    zeroTrustCookiesOnly: true,
    localBarcodeScannerReady: true,
    thermalPrinterReady: true,
  });

  useEffect(() => {
    void fetchWorkstationStatus().then(setWorkstation);
  }, []);

  const activeTab = tabStore.activeTabId ? tabStore.tabs[tabStore.activeTabId] : null;
  const activePatient = useMemo(
    () => SAMPLE_PATIENTS.find((p) => p.patientId === activeTab?.patientId) ?? null,
    [activeTab?.patientId],
  );

  const hisClient = useMemo(
    () => createHisClient("http://127.0.0.1:8088", "11111111-1111-4111-8111-111111111111"),
    [],
  );

  // Effective capabilities are fail-closed on Sign-Out (simulating OpenFGA HIGHER_CONSISTENCY)
  const effectiveCapabilities: CapabilityVector = useMemo(() => {
    if (!signedInShift || !activeTab) {
      return resolveCapabilitiesAfterSignOut(
        activeTab?.capabilities ?? signOutCapabilities(),
      );
    }
    return activeTab.capabilities;
  }, [signedInShift, activeTab]);

  useEffect(() => {
    if (activePatient) {
      setSelectedMarOrderId(activePatient.marOrders[0]?.orderId ?? "");
      setScannedWristband("");
      setScannedMedication("");
    }
  }, [activePatient?.patientId]);

  useEffect(() => {
    if (!liveBffMode) return;
    const wardSlug = selectedWard.toLowerCase().replace(/[^a-z0-9]+/g, "-");
    void hisClient.fetchWardRoster(wardSlug).catch((err: { message?: string }) => {
      setStatusBanner(err.message ?? "Live BFF ward roster check failed fail-closed.");
    });
  }, [liveBffMode, selectedWard, hisClient]);

  useEffect(() => {
    if (!liveBffMode || !activeTab) return;
    void hisClient
      .fetchCapabilities("patient_chart", activeTab.patientId, "higher")
      .then((env) => {
        setTabStore((s) => setTabCapabilities(s, activeTab.tabId, env.capabilities));
      })
      .catch((err: { message?: string }) => {
        setTabStore((s) => setTabCapabilities(s, activeTab.tabId, denyAllCapabilities()));
        setStatusBanner(err.message ?? "BFF capability check failed; chart locked fail-closed.");
      });
  }, [liveBffMode, activeTab?.tabId, activeTab?.patientId, signedInShift, hisClient]);

  useEffect(() => {
    if (!pendingWildcardJumpRef.current || activeChartTab !== "Notes" || !activeTab) return;
    if (!noteEditorRef.current) return;
    pendingWildcardJumpRef.current = false;
    const spans = findWildcardSpans(activeTab.noteDraft);
    if (spans.length > 0) {
      const cur = noteEditorRef.current.selectionEnd ?? 0;
      const nextSpan = spans.find((s) => s.start >= cur) ?? spans[0];
      noteEditorRef.current.focus();
      noteEditorRef.current.setSelectionRange(nextSpan.start, nextSpan.end);
      lastWildcardSelectionRef.current = { start: nextSpan.start, end: nextSpan.end };
      setStatusBanner(
        `F2 jumped to '***' wildcard (${spans.length} remaining) at offset ${nextSpan.start}.`,
      );
    } else {
      setStatusBanner("No unresolved '***' wildcards in note draft.");
    }
  }, [activeChartTab, activeTab?.tabId, activeTab?.noteDraft]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const action = resolveShortcutAction({
        key: e.key,
        ctrlKey: e.ctrlKey,
        altKey: e.altKey,
      });
      if (!action) return;
      if (action === "OPEN_CHART_SEARCH") {
        e.preventDefault();
        setShowChartSearch((prev) => !prev);
      } else if (action === "TOGGLE_EPIC_MENU") {
        e.preventDefault();
        setShowEpicMenu((prev) => !prev);
      } else if (action === "SMARTLIST_WILDCARD_JUMP" && activeTab && effectiveCapabilities.can_edit) {
        e.preventDefault();
        if (activeChartTab !== "Notes") {
          pendingWildcardJumpRef.current = true;
          setActiveChartTab("Notes");
          return;
        }
        const spans = findWildcardSpans(activeTab.noteDraft);
        if (spans.length > 0 && noteEditorRef.current) {
          const cur = noteEditorRef.current.selectionEnd ?? 0;
          const nextSpan = spans.find((s) => s.start >= cur) ?? spans[0];
          noteEditorRef.current.focus();
          noteEditorRef.current.setSelectionRange(nextSpan.start, nextSpan.end);
          lastWildcardSelectionRef.current = { start: nextSpan.start, end: nextSpan.end };
          setStatusBanner(
            `F2 jumped to '***' wildcard (${spans.length} remaining) at offset ${nextSpan.start}.`,
          );
        } else {
          setStatusBanner("No unresolved '***' wildcards in note draft.");
        }
      } else if (action === "FLOWSHEET_COMMENT") {
        e.preventDefault();
        setActiveChartTab("Flowsheet");
        setStatusBanner("F6 Flowsheet Comment focus activated.");
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [activeTab, activeChartTab, effectiveCapabilities.can_edit]);

  const activeMarOrder =
    activePatient?.marOrders.find((o) => o.orderId === selectedMarOrderId) ??
    activePatient?.marOrders[0];

  const marDoubleScan = useMemo(() => {
    if (!activePatient || !activeMarOrder) {
      return evaluateDoubleScan({
        expectedMrn: "",
        expectedMedBarcode: "",
        scannedWristband: "",
        scannedMedication: "",
      });
    }
    return evaluateDoubleScan({
      expectedMrn: activePatient.mrn,
      expectedMedBarcode: activeMarOrder.expectedBarcode,
      scannedWristband,
      scannedMedication,
    });
  }, [activePatient, activeMarOrder, scannedWristband, scannedMedication]);

  const handleOpenPatientFromRoster = (patient: SamplePatient) => {
    const tabId = `tab-${patient.patientId}`;
    setTabStore((prev) =>
      openPatientTab(prev, {
        tabId,
        patientId: patient.patientId,
        mrn: patient.mrn,
        accountNo: patient.accountNo,
        patientName: patient.fullName,
        capabilities: liveBffMode ? denyAllCapabilities() : patient.capabilities,
        macroLines: patient.macroPresetLines,
      }),
    );
    setShowWardRoster(false);
    setStatusBanner(`Opened isolated chart tab for ${patient.fullName} (${patient.mrn}).`);
  };

  const handleOpenQrModal = () => {
    setVerifyTargetId("");
    setVerifyName("");
    setVerifySex("F");
    setVerifyDob("");
    setVerifyMrn("");
    setShowQrModal(true);
  };

  const handleThreePlusOneOpen = () => {
    const candidate = SAMPLE_PATIENTS.find((p) => p.patientId === verifyTargetId);
    if (!candidate) {
      setStatusBanner("Select a specific patient row first — auto-selection is disabled.");
      return;
    }
    const check = verifyThreePlusOne(
      {
        fullName: candidate.fullName,
        legalSex: candidate.legalSex,
        dob: candidate.dob,
        mrn: candidate.mrn,
      },
      {
        fullName: verifyName,
        legalSex: verifySex,
        dob: verifyDob,
        mrn: verifyMrn,
      },
    );
    setStatusBanner(check.reason);
    if (check.verified) {
      setShowQrModal(false);
      setVerifyTargetId("");
      setVerifyName("");
      setVerifyDob("");
      setVerifyMrn("");
      handleOpenPatientFromRoster(candidate);
    }
  };

  const handleAdministerDose = async () => {
    if (!activePatient || !activeTab || !activeMarOrder || !effectiveCapabilities.can_edit) return;
    if (activeTab.administeredOrderIds[activeMarOrder.orderId]) return;
    const nativeCheck = await verifyDoubleScanNative({
      expectedMrn: activePatient.mrn,
      expectedMedBarcode: activeMarOrder.expectedBarcode,
      scannedWristband,
      scannedMedication,
    });
    if (!nativeCheck.administerUnlocked) {
      setStatusBanner(nativeCheck.reason);
      return;
    }
    const attemptKey =
      typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
        ? crypto.randomUUID()
        : `mar-${activeTab.tabId}-${activeMarOrder.orderId}-${Date.now()}`;
    setTabStore((s) =>
      markTabOrderAdministered(s, activeTab.tabId, activeMarOrder.orderId, attemptKey),
    );
    setStatusBanner(
      `Administered ${activeMarOrder.medicationTallman} to ${activePatient.mrn} (idempotency ${attemptKey.slice(0, 8)}).`,
    );
  };

  const handlePreviewZpl = async (orderSummary: string) => {
    if (!activePatient || !activeTab) return;
    const zpl = await renderThermalLabelPreview({
      fullName: activePatient.fullName,
      dob: activePatient.dob,
      mrn: activePatient.mrn,
      orderSummary,
    });
    setTabStore((s) => updateTabZplPreview(s, activeTab.tabId, zpl));
  };

  const filteredSearchHits = useMemo(() => {
    const q = chartSearchQuery.trim().toLowerCase();
    if (!activePatient || !q) return [];
    const items = [
      ...activePatient.notes.map((n) => `Note (${n.date}): ${n.title} — ${n.body}`),
      ...activePatient.labs.map((l) => `Lab (${l.date}): ${l.test} = ${l.result} [${l.flag}]`),
      ...activePatient.marOrders.map((m) => `MAR: ${m.medicationTallman} (${m.status})`),
      ...activePatient.allergies.map((a) => `Allergy: ${a}`),
    ];
    return items.filter((item) => item.toLowerCase().includes(q));
  }, [activePatient, chartSearchQuery]);

  return (
    <div className="his-shell" data-ui-scenario={displayScenario}>
      {/* Top Hospital Header */}
      <header className="top-bar">
        <div className="top-bar-left">
          <button
            type="button"
            className="epic-menu-btn"
            aria-label="Global Menu (Alt)"
            onClick={() => setShowEpicMenu((v) => !v)}
          >
            HIS Menu
          </button>
          <div className="brand-block">
            <span className="brand-title">St. Jude Memorial Hospital</span>
            <span className="brand-sub">
              Runtime: {workstation.runtime.toUpperCase()} • Zero-Trust BFF Cookie Mode
            </span>
          </div>
        </div>

        <div className="top-bar-controls">
          <label className="ward-label">
            <span>Display</span>
            <select
              aria-label="Clinical Display Scenario"
              value={displayScenario}
              onChange={(e) => setDisplayScenario(e.target.value as DisplayScenario)}
            >
              {Object.values(SCENARIO_METADATA).map((spec) => (
                <option key={spec.id} value={spec.id}>
                  {spec.shortLabel}
                </option>
              ))}
            </select>
          </label>

          <label className="ward-label">
            <span>Unit</span>
            <select
              value={selectedWard}
              onChange={(e) => setSelectedWard(e.target.value as SamplePatient["wardCode"])}
            >
              {HOSPITAL_WARDS.map((w) => (
                <option key={w} value={w}>
                  {w}
                </option>
              ))}
            </select>
          </label>

          <button
            type="button"
            className="btn-secondary"
            onClick={() => setShiftHours((h) => (h === 8 ? 12 : 8))}
            title="Click to adjust active shift window (8h / 12h)"
          >
            Shift Timer: {shiftHours}h ({signedInShift ? "07:00–" + (shiftHours === 8 ? "15:00" : "19:00") : "SIGNED OUT"})
          </button>

          <button
            type="button"
            className={liveBffMode ? "btn-signin" : "btn-secondary"}
            onClick={() => {
              const next = !liveBffMode;
              setLiveBffMode(next);
              setStatusBanner(
                next
                  ? "Live his-bff transport enabled (127.0.0.1:8088, HttpOnly cookie + CSRF)."
                  : "Sample Clinical Demo mode active (no live his-server required).",
              );
            }}
          >
            {liveBffMode ? "Mode: Live BFF" : "Mode: Sample Demo"}
          </button>

          <button
            type="button"
            className={signedInShift ? "btn-signout" : "btn-signin"}
            onClick={() => {
              const targetState = !signedInShift;
              if (!liveBffMode) {
                setSignedInShift(targetState);
                if (!targetState) setClaimedPatientIds(new Set());
                setStatusBanner(
                  targetState
                    ? "Ward Sign-In recorded: OpenFGA active_shift_window granted."
                    : "Ward Sign-Out completed: OpenFGA HIGHER_CONSISTENCY revoked chart edit/view.",
                );
                return;
              }
              const shiftId = `shift-${selectedWard.toLowerCase().replace(/[^a-z0-9]+/g, "-")}`;
              if (targetState) {
                void hisClient
                  .signInWardShift(shiftId, shiftHours)
                  .then((env) => {
                    setSignedInShift(env.data.active && env.capabilities.can_view);
                    if (activeTab) {
                      setTabStore((s) => setTabCapabilities(s, activeTab.tabId, env.capabilities));
                    }
                    setStatusBanner(
                      env.capabilities.can_view
                        ? "Live BFF Ward Sign-In confirmed by OpenFGA."
                        : "Live BFF Ward Sign-In returned deny-all capabilities.",
                    );
                  })
                  .catch((err: { message?: string }) => {
                    setSignedInShift(false);
                    if (activeTab) {
                      setTabStore((s) =>
                        setTabCapabilities(s, activeTab.tabId, denyAllCapabilities()),
                      );
                    }
                    setStatusBanner(err.message ?? "BFF shift sign-in failed fail-closed.");
                  });
              } else {
                setClaimedPatientIds(new Set());
                void hisClient
                  .signOutWardShift(shiftId)
                  .then(() => {
                    setSignedInShift(false);
                    if (activeTab) {
                      setTabStore((s) =>
                        setTabCapabilities(s, activeTab.tabId, denyAllCapabilities()),
                      );
                    }
                    setStatusBanner(
                      "Live BFF Ward Sign-Out completed with HIGHER_CONSISTENCY.",
                    );
                  })
                  .catch((err: { message?: string }) => {
                    setSignedInShift(false);
                    if (activeTab) {
                      setTabStore((s) =>
                        setTabCapabilities(s, activeTab.tabId, denyAllCapabilities()),
                      );
                    }
                    setStatusBanner(err.message ?? "BFF shift sign-out failed fail-closed.");
                  });
              }
            }}
          >
            {signedInShift ? "Sign Out Ward" : "Sign In Ward"}
          </button>

          <button
            type="button"
            className="btn-secondary"
            onClick={() => setShowWardRoster((v) => !v)}
          >
            Ward Patient List
          </button>

          <button
            type="button"
            className={showTheBrain ? "btn-primary" : "btn-secondary"}
            onClick={() => setShowTheBrain((v) => !v)}
          >
            The Brain &amp; InBasket ({activePatient ? activePatient.inBasketItems.filter((i) => !acknowledgedInBasketIds.has(i.id)).length : 0})
          </button>

          <button type="button" className="btn-primary" onClick={handleOpenQrModal}>
            QR / 3+1 Check
          </button>

          <button
            type="button"
            className="btn-secondary"
            onClick={() => setShowChartSearch((v) => !v)}
          >
            Chart Search (Ctrl+Space)
          </button>
        </div>
      </header>

      {showEpicMenu && (
        <div className="dropdown-panel" role="region" aria-label="Global HIS Menu">
          <strong>Workstation Status</strong> — Passkeys (`autocomplete="username webauthn"`), OAuth
          2.1 tokens isolated in `his-bff`, OpenFGA `schema 1.1` shift enforcement, local barcode +
          ZPL thermal preview {workstation.thermalPrinterReady ? "ready" : "offline"}.
        </div>
      )}

      {showChartSearch && (
        <div className="dropdown-panel" role="search">
          <div className="row-between">
            <strong>Chart Search (Ctrl+Spacebar)</strong>
            <button type="button" className="btn-link" onClick={() => setShowChartSearch(false)}>
              Close
            </button>
          </div>
          <input
            type="search"
            className="search-input"
            placeholder="Search allergies, notes, labs, MAR orders..."
            value={chartSearchQuery}
            onChange={(e) => setChartSearchQuery(e.target.value)}
            autoFocus
          />
          <ul className="search-results">
            {filteredSearchHits.length === 0 ? (
              <li>Type a clinical term (e.g. Penicillin, WBC, cefTRIAXone)...</li>
            ) : (
              filteredSearchHits.map((hit) => <li key={hit}>{hit}</li>)
            )}
          </ul>
        </div>
      )}

      {/* Multi-Tab Patient Workspace Bar (Isolated Memory Per Tab) */}
      <nav className="patient-tabs-bar" aria-label="Open Patient Charts">
        {tabStore.tabOrder.map((tabId) => {
          const tab = tabStore.tabs[tabId];
          const isCurrent = tabId === tabStore.activeTabId;
          return (
            <div key={tabId} className={isCurrent ? "ptab ptab-active" : "ptab"}>
              <button
                type="button"
                className="ptab-select"
                onClick={() => setTabStore((s) => ({ ...s, activeTabId: tabId }))}
              >
                {tab.patientName} ({tab.mrn})
              </button>
              <button
                type="button"
                className="ptab-close"
                aria-label={`Close ${tab.patientName}`}
                onClick={() => setTabStore((s) => closePatientTab(s, tabId))}
              >
                ×
              </button>
            </div>
          );
        })}
        <button type="button" className="btn-link" onClick={() => setShowWardRoster(true)}>
          + Open Patient Chart
        </button>
      </nav>

      {/* Capability & Clinical Status Banner */}
      <div className="status-strip" role="status">
        <span>{statusBanner}</span>
        <span className="cap-pills">
          Capabilities: view={String(effectiveCapabilities.can_view)} | edit=
          {String(effectiveCapabilities.can_edit)} | share={String(effectiveCapabilities.can_share)}
        </span>
      </div>

      {/* 4-Pane Ward Roster Drawer */}
      {showWardRoster && (
        <PatientListWorkspace
          patients={SAMPLE_PATIENTS}
          selectedWard={selectedWard}
          onSelectWard={setSelectedWard}
          claimedPatientIds={claimedPatientIds}
          onToggleClaimPatient={(patientId) =>
            setClaimedPatientIds((prev) => {
              const next = new Set(prev);
              if (next.has(patientId)) {
                next.delete(patientId);
              } else {
                next.add(patientId);
              }
              return next;
            })
          }
          onOpenPatientChart={handleOpenPatientFromRoster}
          onClose={() => setShowWardRoster(false)}
        />
      )}

      {/* 3+1 Patient Verification Modal (Never auto-selects first row) */}
      {showQrModal && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="3+1 Verification">
          <div className="modal-card">
            <h3>3+1 Patient Verification &amp; QR Check</h3>
            <p className="muted">
              Select target chart explicitly (no auto-select) and match Full Legal Name, Legal Sex,
              DOB, and MRN.
            </p>
            <div className="form-grid">
              <label>
                Target Roster Chart
                <select value={verifyTargetId} onChange={(e) => setVerifyTargetId(e.target.value)}>
                  <option value="">-- Select patient manually --</option>
                  {SAMPLE_PATIENTS.map((p) => (
                    <option key={p.patientId} value={p.patientId}>
                      {p.fullName} ({p.mrn})
                    </option>
                  ))}
                </select>
              </label>
              <label>
                Full Legal Name
                <input
                  value={verifyName}
                  onChange={(e) => setVerifyName(e.target.value)}
                  placeholder="Maria Elena Santos"
                />
              </label>
              <label>
                Legal Sex
                <select value={verifySex} onChange={(e) => setVerifySex(e.target.value as "F" | "M")}>
                  <option value="F">F</option>
                  <option value="M">M</option>
                </select>
              </label>
              <label>
                Date of Birth (YYYY-MM-DD)
                <input
                  value={verifyDob}
                  onChange={(e) => setVerifyDob(e.target.value)}
                  placeholder="1986-04-12"
                />
              </label>
              <label>
                MRN# / Wristband QR
                <input
                  value={verifyMrn}
                  onChange={(e) => setVerifyMrn(e.target.value)}
                  placeholder="MRN-8849201"
                />
              </label>
            </div>
            <div className="row-end">
              <button type="button" className="btn-secondary" onClick={() => setShowQrModal(false)}>
                Cancel
              </button>
              <button type="button" className="btn-primary" onClick={handleThreePlusOneOpen}>
                Verify 3+1 &amp; Open
              </button>
            </div>
          </div>
        </div>
      )}

      {/* The Brain 12h Nursing Timeline & InBasket Drawer */}
      {showTheBrain && activePatient && (
        <TheBrainTimeline
          patientName={activePatient.fullName}
          shiftHours={shiftHours}
          tasks={activePatient.brainTasks}
          inBasketItems={activePatient.inBasketItems}
          onJumpToTab={(tab) => {
            setActiveChartTab(tab);
            setShowTheBrain(false);
          }}
          acknowledgedIds={acknowledgedInBasketIds}
          onAcknowledgeInBasket={(id) =>
            setAcknowledgedInBasketIds((prev) => new Set([...prev, id]))
          }
          onClose={() => setShowTheBrain(false)}
        />
      )}

      {/* Main Split Workspace: Left Storyboard + 7-Tab Clinical Chart */}
      {!activePatient || !effectiveCapabilities.can_view ? (
        <main className="denied-state">
          <h2>Chart Access Locked (Fail-Closed OpenFGA Policy)</h2>
          <p>
            {!signedInShift
              ? "You are currently signed out of the ward shift. Click 'Sign In Ward' to obtain active_shift_window chart access."
              : "No patient chart tab is active or capability can_view is false."}
          </p>
          <button type="button" className="btn-primary" onClick={() => setShowWardRoster(true)}>
            Open Ward Patient List
          </button>
        </main>
      ) : (
        <div className="workspace-grid">
          <Storyboard patient={activePatient} onQuickQrClick={handleOpenQrModal} />

          <main className="chart-main">
            <SpotlightBar
              metrics={activePatient.spotlightMetrics}
              pinnedIds={pinnedSpotlightIds}
              onTogglePin={(id) =>
                setPinnedSpotlightIds((prev) => toggleSpotlightMetric(prev, id, 4))
              }
            />

            {/* 7-Tab Chart Header */}
            <nav className="chart-tabs" aria-label="Primary Chart Tabs">
              {CHART_TABS.map((tab) => (
                <button
                  key={tab}
                  type="button"
                  className={activeChartTab === tab ? "ctab ctab-active" : "ctab"}
                  onClick={() => setActiveChartTab(tab)}
                >
                  {tab}
                </button>
              ))}
            </nav>

            {activeChartTab === "Chart Review" && (
              <section className="panel">
                <div className="row-between">
                  <div className="subtabs">
                    {CHART_REVIEW_SUBTABS.map((sub) => (
                      <button
                        key={sub}
                        type="button"
                        className={activeReviewSubTab === sub ? "subtab subtab-active" : "subtab"}
                        onClick={() => setActiveReviewSubTab(sub)}
                      >
                        {sub}
                      </button>
                    ))}
                  </div>
                  <div className="btn-group">
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() =>
                        setStatusBanner(
                          `Print preview stamped: ${activePatient.fullName} | DOB ${activePatient.dob} | ${activePatient.mrn} / Acct ${activePatient.accountNo}`,
                        )
                      }
                    >
                      PRINT (3-Point Stamped)
                    </button>
                    <button
                      type="button"
                      className="btn-secondary"
                      disabled={!effectiveCapabilities.can_edit}
                      onClick={() => setStatusBanner("Document scanner trigger queued cleanly.")}
                    >
                      Attach File
                    </button>
                  </div>
                </div>

                {activeReviewSubTab === "Summary" && (
                  <div className="summary-stack">
                    <div className="card-box">
                      <h3>Admitting Diagnosis &amp; Reason for Hospitalization</h3>
                      <p>
                        <strong>{activePatient.admittingDiagnosis}</strong>
                      </p>
                      <p>{activePatient.reasonForHospitalization}</p>
                    </div>
                    <div className="card-box">
                      <h3>7-Day Graphic Vitals Trend</h3>
                      <VitalsChart points={activePatient.vitals7Day} />
                    </div>
                    <div className="card-box">
                      <h3>Hospital Encounters</h3>
                      <table className="data-table">
                        <thead>
                          <tr>
                            <th>Date</th>
                            <th>Location</th>
                            <th>Provider</th>
                            <th>Type</th>
                            <th>Summary</th>
                          </tr>
                        </thead>
                        <tbody>
                          {activePatient.encounters.map((enc) => (
                            <tr key={`${enc.date}-${enc.location}`}>
                              <td>{enc.date}</td>
                              <td>{enc.location}</td>
                              <td>{enc.provider}</td>
                              <td>
                                {enc.careEverywhereExternal && (
                                  <span
                                    className="care-everywhere-e"
                                    role="img"
                                    aria-label="External (Care Everywhere)"
                                    title="External (Care Everywhere)"
                                  >
                                    e
                                  </span>
                                )}
                                {enc.type}
                              </td>
                              <td>{enc.summary}</td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  </div>
                )}

                {activeReviewSubTab === "Synopsis" && (
                  <SynopsisTimeline
                    patient={activePatient}
                    pinnedIds={pinnedSpotlightIds}
                    onTogglePin={(id) =>
                      setPinnedSpotlightIds((prev) => toggleSpotlightMetric(prev, id, 4))
                    }
                  />
                )}

                {activeReviewSubTab === "Encounter" && (
                  <table className="data-table">
                    <thead>
                      <tr>
                        <th>Dates</th>
                        <th>Encounters</th>
                        <th>Provider</th>
                        <th>Clinical Summary</th>
                      </tr>
                    </thead>
                    <tbody>
                      {activePatient.encounters.map((enc) => (
                        <tr key={`${enc.date}-${enc.type}`}>
                          <td>{enc.date}</td>
                          <td>
                            {enc.careEverywhereExternal && (
                              <span
                                className="care-everywhere-e"
                                role="img"
                                aria-label="External (Care Everywhere)"
                                title="External (Care Everywhere)"
                              >
                                e
                              </span>
                            )}
                            {enc.type} — {enc.location}
                          </td>
                          <td>{enc.provider}</td>
                          <td>{enc.summary}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                )}

                {activeReviewSubTab === "Note" && (
                  <div className="summary-stack">
                    {activePatient.notes.map((n) => (
                      <article key={n.title} className="card-box">
                        <div className="row-between">
                          <strong>
                            {n.careEverywhereExternal && (
                              <span
                                className="care-everywhere-e"
                                role="img"
                                aria-label="External (Care Everywhere)"
                                title="External (Care Everywhere)"
                              >
                                e
                              </span>
                            )}
                            {n.title}
                          </strong>
                          <span className="muted">
                            {n.date} • {n.author}
                          </span>
                        </div>
                        <p>{n.body}</p>
                      </article>
                    ))}
                  </div>
                )}

                {activeReviewSubTab === "Procedure" && (
                  <ul className="plain-list">
                    {activePatient.procedures.map((pr) => (
                      <li key={pr.name}>
                        <strong>{pr.date}</strong> — {pr.name}: {pr.summary}
                      </li>
                    ))}
                  </ul>
                )}

                {activeReviewSubTab === "Labs" && (
                  <div className="summary-stack">
                    <div className="row-between">
                      <strong>Laboratory Results (3-Tier Anti-Fatigue Filter)</strong>
                      <button
                        type="button"
                        className={abnormalOnlyAlerts ? "pill pill-active" : "pill"}
                        onClick={() => setAbnormalOnlyAlerts((v) => !v)}
                      >
                        {abnormalOnlyAlerts ? "✓ Showing Abnormal / Panic Only" : "Abnormal / Panic Only"}
                      </button>
                    </div>
                    <table className="data-table">
                      <thead>
                        <tr>
                          <th>Date</th>
                          <th>Test</th>
                          <th>Result</th>
                          <th>Flag (Icon + Text)</th>
                        </tr>
                      </thead>
                      <tbody>
                        {filterClinicalAlerts(
                          activePatient.labs.map((l) => ({ ...l, dedupeKey: `${l.date}-${l.test}` })),
                          { abnormalOnly: abnormalOnlyAlerts, deduplicate: true },
                        ).map((l) => (
                          <tr key={`${l.date}-${l.test}`}>
                            <td>{l.date}</td>
                            <td>{l.test}</td>
                            <td>{l.result}</td>
                            <td>{renderClinicalFlagBadge(l.flag)}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}

                {activeReviewSubTab === "Diagnostic Scans" && (
                  <ul className="plain-list">
                    {activePatient.scans.map((s) => (
                      <li key={s.modality}>
                        <strong>
                          {s.date} ({s.modality})
                        </strong>
                        : {s.impression}
                      </li>
                    ))}
                  </ul>
                )}

                {activeReviewSubTab === "Media" && (
                  <ul className="plain-list">
                    {activePatient.media.map((m) => (
                      <li key={m.title}>
                        <strong>{m.date}</strong> — {m.title} [{m.kind}]
                      </li>
                    ))}
                  </ul>
                )}
              </section>
            )}

            {activeChartTab === "Flowsheet" && activeTab && (
              <section className="panel">
                <div className="row-between">
                  <div className="subtabs">
                    {FLOWSHEET_SUBTABS.map((sub) => (
                      <button
                        key={sub}
                        type="button"
                        className={activeFlowsheetSubTab === sub ? "subtab subtab-active" : "subtab"}
                        onClick={() => setActiveFlowsheetSubTab(sub)}
                      >
                        {sub}
                      </button>
                    ))}
                  </div>
                  <button
                    type="button"
                    className="btn-secondary"
                    disabled={!effectiveCapabilities.can_edit}
                    onClick={() => setNowColumnTimestamp(new Date().toLocaleTimeString())}
                  >
                    Now (n) Column
                  </button>
                </div>

                <div className="interval-strip" aria-label="12 Flowsheet Intervals">
                  {FLOWSHEET_INTERVALS.map((interval) => (
                    <button
                      key={interval}
                      type="button"
                      className={activeInterval === interval ? "pill pill-active" : "pill"}
                      onClick={() => setActiveInterval(interval)}
                    >
                      {interval}
                    </button>
                  ))}
                  {nowColumnTimestamp && (
                    <span className="badge badge-info">Active Now Column: {nowColumnTimestamp}</span>
                  )}
                </div>

                <div className="card-box">
                  <h4>
                    Flowsheet Macro — {activeFlowsheetSubTab} ({activeInterval}) — Line-by-Line
                    Verification Required
                  </h4>
                  <ul className="macro-list">
                    {activeTab.macroLines.map((line) => (
                      <li key={line.id}>
                        <label className="macro-item">
                          <input
                            type="checkbox"
                            checked={line.verified}
                            disabled={!effectiveCapabilities.can_edit}
                            onChange={(e) => {
                              const checked = e.target.checked;
                              setTabStore((s) => {
                                const cur = s.tabs[activeTab.tabId]?.macroLines ?? [];
                                return updateTabMacroLines(
                                  s,
                                  activeTab.tabId,
                                  cur.map((item) =>
                                    item.id === line.id ? { ...item, verified: checked } : item,
                                  ),
                                );
                              });
                            }}
                          />
                          <span>
                            <strong>{line.label}:</strong> {line.value}
                          </span>
                        </label>
                      </li>
                    ))}
                  </ul>

                  <label className="comment-field">
                    <span>F6 Clinical Comment ({activePatient.mrn}):</span>
                    <input
                      value={activeTab.flowsheetComment}
                      disabled={!effectiveCapabilities.can_edit}
                      onChange={(e) => {
                        const val = e.target.value;
                        setTabStore((s) => updateTabFlowsheetComment(s, activeTab.tabId, val));
                      }}
                      placeholder="Enter flowsheet line comment..."
                    />
                  </label>

                  <button
                    type="button"
                    className="btn-primary"
                    disabled={
                      !effectiveCapabilities.can_edit ||
                      !canCommitFlowsheetMacro(activeTab.macroLines)
                    }
                    onClick={() =>
                      setStatusBanner(
                        `Committed verified Flowsheet Macro (${activeTab.macroLines.length} lines) to ${activePatient.mrn}.`,
                      )
                    }
                  >
                    {canCommitFlowsheetMacro(activeTab.macroLines)
                      ? "Save Verified Macro"
                      : "Verify All Lines to Unlock Save"}
                  </button>
                </div>
              </section>
            )}

            {activeChartTab === "MAR" && activeTab && (
              <section className="panel">
                <h3>Bedside Double-Scan MAR (TALLman Lettering + Lock Guard)</h3>
                <div className="mar-grid">
                  {activePatient.marOrders.map((order) => {
                    const isDone = activeTab.administeredOrderIds[order.orderId];
                    return (
                      <div key={order.orderId} className="card-box">
                        <div className="row-between">
                          <strong className="tallman-drug">{order.medicationTallman}</strong>
                          <span
                            className={
                              isDone
                                ? "badge badge-info"
                                : order.status === "OVERDUE"
                                  ? "badge badge-alert"
                                  : "badge badge-warn"
                            }
                          >
                            {isDone
                              ? "✓ ADMINISTERED"
                              : order.status === "OVERDUE"
                                ? "⚠ OVERDUE"
                                : "◷ DUE"}
                          </span>
                        </div>
                        <div className="muted">
                          {order.doseAndRoute} • Scheduled {order.schedule} •{" "}
                          {formatCentavosPhp(order.unitCostCents)}
                        </div>
                        <div className="btn-group">
                          <button
                            type="button"
                            className="btn-secondary"
                            onClick={() => setSelectedMarOrderId(order.orderId)}
                          >
                            Select for Double-Scan ({order.expectedBarcode})
                          </button>
                          <button
                            type="button"
                            className="btn-secondary"
                            onClick={() => void handlePreviewZpl(order.medicationTallman)}
                          >
                            Thermal Label ZPL
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>

                {activeMarOrder && (
                  <div className="card-box double-scan-box">
                    <h4>Active Double-Scan Check: {activeMarOrder.medicationTallman}</h4>
                    <div className="form-grid">
                      <label>
                        1. Patient Wristband MRN (Expected: {activePatient.mrn})
                        <input
                          value={scannedWristband}
                          onChange={(e) => setScannedWristband(e.target.value)}
                          placeholder={activePatient.mrn}
                        />
                      </label>
                      <label>
                        2. Medication Barcode (Expected: {activeMarOrder.expectedBarcode})
                        <input
                          value={scannedMedication}
                          onChange={(e) => setScannedMedication(e.target.value)}
                          placeholder={activeMarOrder.expectedBarcode}
                        />
                      </label>
                    </div>
                    <p className={marDoubleScan.administerUnlocked ? "ok-text" : "warn-text"}>
                      {marDoubleScan.reason}
                    </p>
                    <button
                      type="button"
                      className="btn-primary"
                      disabled={
                        !effectiveCapabilities.can_edit ||
                        !marDoubleScan.administerUnlocked ||
                        Boolean(activeTab.administeredOrderIds[activeMarOrder.orderId])
                      }
                      onClick={() => void handleAdministerDose()}
                    >
                      {activeTab.administeredOrderIds[activeMarOrder.orderId]
                        ? "✓ Dose Administered (Idempotent)"
                        : marDoubleScan.administerUnlocked
                          ? "✓ Administer Dose"
                          : "🔒 Administer Dose Locked"}
                    </button>
                  </div>
                )}

                {activeTab.zplPreview && (
                  <pre className="zpl-box" aria-label="Thermal Label ZPL Preview">
                    {activeTab.zplPreview}
                  </pre>
                )}
              </section>
            )}

            {activeChartTab === "Notes" && activeTab && (() => {
              const latestV = activePatient.vitals7Day[activePatient.vitals7Day.length - 1];
              const smartCtx = {
                fullName: activePatient.fullName,
                ageYears: activePatient.ageYears,
                mrn: activePatient.mrn,
                latestVitals: latestV
                  ? `HR ${latestV.hr}, BP ${latestV.sbp}/${latestV.dbp}, SpO2 ${latestV.spo2}% (${latestV.o2Note})`
                  : "Pending",
                allergies: activePatient.allergies,
              };
              const signCheck = canSignClinicalNote(activeTab.noteDraft);
              const wildcardSpans = findWildcardSpans(activeTab.noteDraft);
              return (
                <section className="panel">
                  <div className="row-between">
                    <h3>Clinical Notes (SmartTools + F2 `***` Jump + Non-Legal Sticky Notes)</h3>
                    <div className="btn-group">
                      {Object.keys(DEFAULT_SMART_PHRASES).map((phraseKey) => (
                        <button
                          key={phraseKey}
                          type="button"
                          className="btn-secondary"
                          disabled={!effectiveCapabilities.can_edit}
                          onClick={() =>
                            setTabStore((s) => {
                              const nextText = expandSmartTools(
                                `${activeTab.noteDraft}\n${phraseKey}`.trim(),
                                smartCtx,
                              );
                              return updateTabNoteDraft(s, activeTab.tabId, nextText);
                            })
                          }
                        >
                          Insert {phraseKey}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div className="btn-group" aria-label="SmartList Dropdown Pickers">
                    {Object.entries(SMART_LIST_OPTIONS).map(([listName, choices]) => (
                      <label key={listName} className="ward-label">
                        <span>{listName}</span>
                        <select
                          defaultValue=""
                          disabled={!effectiveCapabilities.can_edit}
                          onChange={(e) => {
                            const val = e.target.value;
                            if (!val) return;
                            const sel = lastWildcardSelectionRef.current;
                            setTabStore((s) => {
                              const cur = s.tabs[activeTab.tabId]?.noteDraft ?? "";
                              const next = replaceWildcardAt(cur, sel.start, sel.end, val);
                              lastWildcardSelectionRef.current = {
                                start: next.cursorOffset,
                                end: next.cursorOffset,
                              };
                              return updateTabNoteDraft(s, activeTab.tabId, next.text);
                            });
                            e.target.value = "";
                          }}
                        >
                          <option value="">-- SmartList ({listName}) --</option>
                          {choices.map((c) => (
                            <option key={c} value={c}>
                              {c}
                            </option>
                          ))}
                        </select>
                      </label>
                    ))}
                  </div>

                  <textarea
                    ref={noteEditorRef}
                    rows={6}
                    className="note-editor"
                    disabled={!effectiveCapabilities.can_edit}
                    value={activeTab.noteDraft}
                    onSelect={(e) => {
                      lastWildcardSelectionRef.current = {
                        start: e.currentTarget.selectionStart ?? 0,
                        end: e.currentTarget.selectionEnd ?? 0,
                      };
                    }}
                    onChange={(e) => {
                      const raw = e.target.value;
                      const selEnd = e.target.selectionEnd ?? raw.length;
                      const shouldExpand = /[\s\n.,;:!?@)]$/.test(raw.slice(0, selEnd));
                      const nextText = shouldExpand ? expandSmartTools(raw, smartCtx) : raw;
                      setTabStore((s) => updateTabNoteDraft(s, activeTab.tabId, nextText));
                    }}
                    placeholder="Type .cap_progress + space, @NAME@, @VITALS@, @ALLERGIES@, or *** wildcards (F2 jumps)..."
                  />

                  <div
                    className={wildcardSpans.length > 0 ? "badge badge-alert" : "badge badge-info"}
                    role="status"
                  >
                    {wildcardSpans.length > 0
                      ? `⛔ ${signCheck.reason}`
                      : `✓ ${signCheck.reason}`}
                  </div>

                  <div className="sticky-grid">
                    <div className="sticky-yellow">
                      <strong>Personal Sticky Note (Yellow — Non-Legal Scratchpad)</strong>
                      <textarea
                        rows={3}
                        value={activeTab.stickyNotePersonal}
                        onChange={(e) => {
                          const val = e.target.value;
                          setTabStore((s) =>
                            updateTabStickyNotes(s, activeTab.tabId, val, activeTab.stickyNoteSpecialty),
                          );
                        }}
                      />
                    </div>
                    <div className="sticky-blue">
                      <strong>Team / Specialty Sticky Note (Blue — Non-Legal Scratchpad)</strong>
                      <textarea
                        rows={3}
                        value={activeTab.stickyNoteSpecialty}
                        onChange={(e) => {
                          const val = e.target.value;
                          setTabStore((s) =>
                            updateTabStickyNotes(s, activeTab.tabId, activeTab.stickyNotePersonal, val),
                          );
                        }}
                      />
                    </div>
                  </div>
                  <div className="btn-group">
                    <button
                      type="button"
                      className="btn-secondary"
                      disabled={!effectiveCapabilities.can_edit}
                      onClick={() => {
                        const payload = buildTabSubmissionPayload(tabStore, activeTab.tabId);
                        setStatusBanner(
                          `Note draft staged for ${payload.mrn} (${payload.noteDraft.length} chars, isolated to tab ${activeTab.tabId}).`,
                        );
                      }}
                    >
                      Save Isolated Note Draft
                    </button>
                    <button
                      type="button"
                      className="btn-primary"
                      disabled={!effectiveCapabilities.can_edit || !signCheck.allowed}
                      onClick={() => {
                        const stamp = new Date().toLocaleTimeString();
                        setTabStore((s) => setTabSignedNote(s, activeTab.tabId, stamp));
                        setStatusBanner(
                          `Legal clinical note signed for ${activePatient.mrn} at ${stamp}.`,
                        );
                      }}
                    >
                      {activeTab.signedNoteStamp
                        ? `✓ Signed (${activeTab.signedNoteStamp})`
                        : signCheck.allowed
                          ? "Sign Legal Note"
                          : "🔒 Resolve *** Wildcards to Sign"}
                    </button>
                  </div>
                </section>
              );
            })()}

            {activeChartTab === "Result Review" && (
              <section className="panel">
                <div className="row-between">
                  <h3>Result Review (Labs &amp; Imaging Provenance)</h3>
                  <button
                    type="button"
                    className={abnormalOnlyAlerts ? "pill pill-active" : "pill"}
                    onClick={() => setAbnormalOnlyAlerts((v) => !v)}
                  >
                    {abnormalOnlyAlerts ? "✓ Showing Abnormal / Panic Only" : "Abnormal / Panic Only"}
                  </button>
                </div>
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>Date</th>
                      <th>Study / Test</th>
                      <th>Result</th>
                      <th>Status</th>
                    </tr>
                  </thead>
                  <tbody>
                    {filterClinicalAlerts(
                      activePatient.labs.map((l) => ({ ...l, dedupeKey: `${l.date}-${l.test}` })),
                      { abnormalOnly: abnormalOnlyAlerts, deduplicate: true },
                    ).map((l) => (
                      <tr key={`rr-${l.date}-${l.test}`}>
                        <td>{l.date}</td>
                        <td>{l.test}</td>
                        <td>{l.result}</td>
                        <td>{renderClinicalFlagBadge(l.flag)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </section>
            )}

            {activeChartTab === "Admit/Discharge" && (
              <section className="panel">
                <div className="row-between">
                  <h3>Admitting &amp; Philippine PhilHealth Staging (RA 10173 / eClaims Ready)</h3>
                  <span className="badge badge-warn">
                    ⚠ STAGED_MOCK ACTIVE — Zero External PHI Transmission
                  </span>
                </div>
                <div className="card-box">
                  <p>
                    <strong>PhilHealth 2-9-1 PIN:</strong> {activePatient.philhealthPin} |{" "}
                    <strong>eCEWS:</strong> {activePatient.ecewsStatus} (
                    {activePatient.ecewsTrackingRef}) — Manual PBEF attachment suppressed.
                  </p>
                  <p>
                    <strong>1st Case Rate ({activePatient.acrFirstCase.code}):</strong> Facility{" "}
                    {formatCentavosPhp(activePatient.acrFirstCase.facilityCents)} + PF{" "}
                    {formatCentavosPhp(activePatient.acrFirstCase.pfCents)} ={" "}
                    {formatCentavosPhp(
                      activePatient.acrFirstCase.facilityCents + activePatient.acrFirstCase.pfCents,
                    )}
                  </p>
                </div>
                <div className="staged-grid">
                  {PHILHEALTH_STAGED_MODULES.map((m) => (
                    <div key={m.key} className="card-box">
                      <strong>{m.label}</strong>
                      <div className="muted">{m.key}</div>
                      <span className="badge badge-warn">
                        {isStagedMock(m.state) ? "◷ STAGED_MOCK" : m.state}
                      </span>
                    </div>
                  ))}
                </div>
                {activeTab && (
                  <HandoffRcmPanel
                    key={activeTab.tabId}
                    patient={activePatient}
                    canEdit={effectiveCapabilities.can_edit}
                    shiftHours={shiftHours}
                    onStatusBanner={setStatusBanner}
                  />
                )}
              </section>
            )}

            {activeChartTab === "Orders" && activeTab && (
              <OrdersSepsisPanel
                key={activeTab.tabId}
                patient={activePatient}
                canEdit={effectiveCapabilities.can_edit}
                onPreviewZpl={(summary) => void handlePreviewZpl(summary)}
                zplPreview={activeTab.zplPreview}
                onStatusBanner={setStatusBanner}
              />
            )}
          </main>
        </div>
      )}

      <footer className="his-footer">
        Conceptual Sample HIS UI (St. Jude Memorial Hospital wireframe) aligned with Epic clinical
        workflows (Hyperspace/Hyperdrive desktop reference, Storyboard, Chart Review, Flowsheets,
        Double-Scan MAR).
      </footer>
    </div>
  );
}

export default App;
