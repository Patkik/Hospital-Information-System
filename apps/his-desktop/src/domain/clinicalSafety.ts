export interface CapabilityVector {
  can_view: boolean;
  can_edit: boolean;
  can_delete: boolean;
  can_share: boolean;
}

export type RolloutState = "STAGED_MOCK" | "PILOT" | "LIVE";

export interface PatientTabState {
  tabId: string;
  patientId: string;
  mrn: string;
  accountNo: string;
  patientName: string;
  capabilities: CapabilityVector;
  noteDraft: string;
  signedNoteStamp: string | null;
  stickyNotePersonal: string;
  stickyNoteSpecialty: string;
  flowsheetComment: string;
  macroLines: FlowsheetMacroLine[];
  zplPreview: string;
  administeredOrderIds: Record<string, boolean>;
  marAttemptKeys: Record<string, string>;
}

export interface TabStore {
  activeTabId: string | null;
  tabOrder: string[];
  tabs: Record<string, PatientTabState>;
}

export interface OpenPatientTabInput {
  tabId: string;
  patientId: string;
  mrn: string;
  accountNo: string;
  patientName: string;
  capabilities: CapabilityVector;
  macroLines?: FlowsheetMacroLine[];
}

export interface DoubleScanInput {
  expectedMrn: string;
  expectedMedBarcode: string;
  scannedWristband: string;
  scannedMedication: string;
}

export interface DoubleScanResult {
  administerUnlocked: boolean;
  wristbandMatched: boolean;
  medicationMatched: boolean;
  reason: string;
}

export interface FlowsheetMacroLine {
  id: string;
  label: string;
  value: string;
  verified: boolean;
}

export interface ThreePlusOneTarget {
  fullName: string;
  legalSex: "F" | "M";
  dob: string;
  mrn: string;
}

export type ShortcutAction =
  | "OPEN_CHART_SEARCH"
  | "SMARTLIST_WILDCARD_JUMP"
  | "FLOWSHEET_COMMENT"
  | "TOGGLE_EPIC_MENU";

export interface BffErrorAlert {
  status: number;
  message: string;
  retryAfterSeconds: number | null;
}

export function denyAllCapabilities(): CapabilityVector {
  return {
    can_view: false,
    can_edit: false,
    can_delete: false,
    can_share: false,
  };
}

export function signOutCapabilities(): CapabilityVector {
  return denyAllCapabilities();
}

export function createTabStore(): TabStore {
  return {
    activeTabId: null,
    tabOrder: [],
    tabs: {},
  };
}

export function openPatientTab(store: TabStore, input: OpenPatientTabInput): TabStore {
  if (store.tabs[input.tabId]) {
    return { ...store, activeTabId: input.tabId };
  }
  const tab: PatientTabState = {
    tabId: input.tabId,
    patientId: input.patientId,
    mrn: input.mrn,
    accountNo: input.accountNo,
    patientName: input.patientName,
    capabilities: input.capabilities,
    noteDraft: "",
    signedNoteStamp: null,
    stickyNotePersonal: "",
    stickyNoteSpecialty: "",
    flowsheetComment: "",
    macroLines: input.macroLines ? [...input.macroLines] : [],
    zplPreview: "",
    administeredOrderIds: {},
    marAttemptKeys: {},
  };
  return {
    activeTabId: input.tabId,
    tabOrder: [...store.tabOrder, input.tabId],
    tabs: {
      ...store.tabs,
      [input.tabId]: tab,
    },
  };
}

export function closePatientTab(store: TabStore, tabId: string): TabStore {
  if (!store.tabs[tabId]) return store;
  const nextOrder = store.tabOrder.filter((id) => id !== tabId);
  const nextTabs = { ...store.tabs };
  delete nextTabs[tabId];
  const nextActive =
    store.activeTabId === tabId ? (nextOrder[0] ?? null) : store.activeTabId;
  return {
    activeTabId: nextActive,
    tabOrder: nextOrder,
    tabs: nextTabs,
  };
}

export function updateTabNoteDraft(store: TabStore, tabId: string, noteDraft: string): TabStore {
  const target = store.tabs[tabId];
  if (!target) return store;
  return {
    ...store,
    tabs: {
      ...store.tabs,
      [tabId]: {
        ...target,
        noteDraft,
        signedNoteStamp: null,
      },
    },
  };
}

export function setTabSignedNote(
  store: TabStore,
  tabId: string,
  signedNoteStamp: string | null,
): TabStore {
  const target = store.tabs[tabId];
  if (!target) return store;
  return {
    ...store,
    tabs: {
      ...store.tabs,
      [tabId]: {
        ...target,
        signedNoteStamp,
      },
    },
  };
}

export function updateTabMacroLines(
  store: TabStore,
  tabId: string,
  macroLines: FlowsheetMacroLine[],
): TabStore {
  const target = store.tabs[tabId];
  if (!target) return store;
  return {
    ...store,
    tabs: {
      ...store.tabs,
      [tabId]: {
        ...target,
        macroLines,
      },
    },
  };
}

export function updateTabZplPreview(store: TabStore, tabId: string, zplPreview: string): TabStore {
  const target = store.tabs[tabId];
  if (!target) return store;
  return {
    ...store,
    tabs: {
      ...store.tabs,
      [tabId]: {
        ...target,
        zplPreview,
      },
    },
  };
}

export function markTabOrderAdministered(
  store: TabStore,
  tabId: string,
  orderId: string,
  idempotencyKey: string,
): TabStore {
  const target = store.tabs[tabId];
  if (!target) return store;
  return {
    ...store,
    tabs: {
      ...store.tabs,
      [tabId]: {
        ...target,
        administeredOrderIds: {
          ...target.administeredOrderIds,
          [orderId]: true,
        },
        marAttemptKeys: {
          ...target.marAttemptKeys,
          [orderId]: idempotencyKey,
        },
      },
    },
  };
}

export function setTabCapabilities(
  store: TabStore,
  tabId: string,
  capabilities: CapabilityVector,
): TabStore {
  const target = store.tabs[tabId];
  if (!target) return store;
  return {
    ...store,
    tabs: {
      ...store.tabs,
      [tabId]: {
        ...target,
        capabilities,
      },
    },
  };
}

export function updateTabStickyNotes(
  store: TabStore,
  tabId: string,
  personal: string,
  specialty: string,
): TabStore {
  const target = store.tabs[tabId];
  if (!target) return store;
  return {
    ...store,
    tabs: {
      ...store.tabs,
      [tabId]: {
        ...target,
        stickyNotePersonal: personal,
        stickyNoteSpecialty: specialty,
      },
    },
  };
}

export function updateTabFlowsheetComment(
  store: TabStore,
  tabId: string,
  flowsheetComment: string,
): TabStore {
  const target = store.tabs[tabId];
  if (!target) return store;
  return {
    ...store,
    tabs: {
      ...store.tabs,
      [tabId]: {
        ...target,
        flowsheetComment,
      },
    },
  };
}

export function buildTabSubmissionPayload(
  store: TabStore,
  tabId: string,
): { patientId: string; mrn: string; accountNo: string; noteDraft: string } {
  const tab = store.tabs[tabId];
  if (!tab) {
    throw new Error("Active patient tab context missing; write blocked fail-closed.");
  }
  return {
    patientId: tab.patientId,
    mrn: tab.mrn,
    accountNo: tab.accountNo,
    noteDraft: tab.noteDraft,
  };
}

export function evaluateDoubleScan(input: DoubleScanInput): DoubleScanResult {
  const wb = input.scannedWristband.trim();
  const med = input.scannedMedication.trim();
  const wristbandMatched = wb.length > 0 && wb === input.expectedMrn.trim();
  const medicationMatched = med.length > 0 && med === input.expectedMedBarcode.trim();

  if (wb.length === 0 || med.length === 0) {
    return {
      administerUnlocked: false,
      wristbandMatched,
      medicationMatched,
      reason: "Locked: Scan BOTH patient wristband MRN and medication barcode.",
    };
  }
  if (!wristbandMatched || !medicationMatched) {
    return {
      administerUnlocked: false,
      wristbandMatched,
      medicationMatched,
      reason: "Blocked: Barcode mismatch detected — verify patient wristband and drug label.",
    };
  }
  return {
    administerUnlocked: true,
    wristbandMatched: true,
    medicationMatched: true,
    reason: "Double-scan verified (patient wristband + medication barcode matched).",
  };
}

export function canCommitFlowsheetMacro(lines: FlowsheetMacroLine[]): boolean {
  return lines.length > 0 && lines.every((line) => line.verified);
}

export function verifyThreePlusOne(
  expected: ThreePlusOneTarget,
  entered: ThreePlusOneTarget,
): { verified: boolean; reason: string } {
  const norm = (v: string) => v.trim().toLowerCase().replace(/\s+/g, " ");
  const ok =
    norm(expected.fullName) === norm(entered.fullName) &&
    expected.legalSex === entered.legalSex &&
    expected.dob.trim() === entered.dob.trim() &&
    expected.mrn.trim().toUpperCase() === entered.mrn.trim().toUpperCase();

  return ok
    ? { verified: true, reason: "3+1 identity verified (Name, Legal Sex, DOB, MRN)." }
    : {
        verified: false,
        reason: "3+1 check incomplete: Full Legal Name, Legal Sex, DOB, and MRN must all match.",
      };
}

export function isStagedMock(state: RolloutState): boolean {
  return state === "STAGED_MOCK";
}

export function assertExternalTransmissionAllowed(state: RolloutState): void {
  if (state === "STAGED_MOCK") {
    throw new Error(
      "External PhilHealth transmission blocked while module is in STAGED_MOCK rollout mode.",
    );
  }
}

export function resolveShortcutAction(event: {
  key: string;
  ctrlKey: boolean;
  altKey: boolean;
}): ShortcutAction | null {
  if (event.ctrlKey && (event.key === " " || event.key === "Spacebar")) {
    return "OPEN_CHART_SEARCH";
  }
  if (event.key === "F2") {
    return "SMARTLIST_WILDCARD_JUMP";
  }
  if (event.key === "F6") {
    return "FLOWSHEET_COMMENT";
  }
  if (event.altKey && event.key === "Alt") {
    return "TOGGLE_EPIC_MENU";
  }
  return null;
}

export function formatBffErrorAlert(
  status: number,
  retryAfterSeconds?: number,
): BffErrorAlert {
  if (status === 429) {
    const secs = retryAfterSeconds && retryAfterSeconds > 0 ? Math.ceil(retryAfterSeconds) : 15;
    return {
      status,
      retryAfterSeconds: secs,
      message: `Rate limit active (HTTP 429). Retry available in ${secs}s.`,
    };
  }
  if (status === 401 || status === 403) {
    return {
      status,
      retryAfterSeconds: null,
      message: "Access denied by BFF session/OpenFGA policy. Verify active shift Sign-In.",
    };
  }
  return {
    status,
    retryAfterSeconds: null,
    message: "Hospital clinical service returned an error. Diagnostic event logged privately.",
  };
}

export async function bffFetchJson<T>(
  baseUrl: string,
  path: string,
  options: {
    method?: "GET" | "POST";
    body?: unknown;
    tenantId?: string;
    extraHeaders?: Record<string, string>;
  } = {},
): Promise<T> {
  const method = options.method ?? "GET";
  const headers: Record<string, string> = {
    "X-Requested-With": "his-desktop",
    ...(options.extraHeaders ?? {}),
  };
  if (options.tenantId) {
    headers["X-Tenant-Id"] = options.tenantId;
  }
  if (options.body !== undefined) {
    headers["Content-Type"] = "application/json";
  }

  const res = await fetch(`${baseUrl}${path}`, {
    method,
    credentials: "include",
    headers,
    body: options.body !== undefined ? JSON.stringify(options.body) : undefined,
  });

  if (!res.ok) {
    const retryRaw = Number(res.headers.get("retry-after") ?? "0");
    throw formatBffErrorAlert(res.status, Number.isFinite(retryRaw) ? retryRaw : undefined);
  }
  return (await res.json()) as T;
}
