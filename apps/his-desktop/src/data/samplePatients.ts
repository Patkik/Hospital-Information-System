import type { CapabilityVector, FlowsheetMacroLine, RolloutState } from "../domain/clinicalSafety";

export type ChartTab =
  | "Chart Review"
  | "Flowsheet"
  | "MAR"
  | "Notes"
  | "Result Review"
  | "Admit/Discharge"
  | "Orders";

export type ChartReviewSubTab =
  | "Summary"
  | "Synopsis"
  | "Encounter"
  | "Note"
  | "Procedure"
  | "Labs"
  | "Diagnostic Scans"
  | "Media";

export interface BrainTask {
  id: string;
  hour: number;
  category: "MED" | "LAB" | "ASSESS" | "WOUND";
  label: string;
  status: "OVERDUE" | "DUE" | "DONE";
}

export interface InBasketItem {
  id: string;
  kind: "CRITICAL_LAB" | "EPCS_COSIGN" | "RX_REFILL" | "STAFF_MSG";
  title: string;
  detail: string;
  urgent: boolean;
}

export interface SpotlightMetric {
  id: string;
  label: string;
  latestValue: string;
  unit: string;
  flag: "NORMAL" | "HIGH" | "LOW" | "PANIC";
}

export type FlowsheetSubTab =
  | "Vitals"
  | "I&O"
  | "Assessment"
  | "Daily Cares"
  | "Drains/Tubes/Wounds"
  | "IV assessment";

export interface VitalDayPoint {
  date: string;
  hr: number;
  sbp: number;
  dbp: number;
  tempC: number;
  spo2: number;
  o2Note: string;
}

export interface MarOrderItem {
  orderId: string;
  medicationTallman: string;
  doseAndRoute: string;
  schedule: string;
  expectedBarcode: string;
  status: "DUE" | "OVERDUE" | "ADMINISTERED";
  unitCostCents: number;
}

export interface SamplePatient {
  patientId: string;
  mrn: string;
  accountNo: string;
  fullName: string;
  initials: string;
  dob: string;
  ageYears: number;
  legalSex: "F" | "M";
  wardCode: "M/S Ward 1" | "M/S Ward 2" | "M/S Ward 3" | "ICU" | "OB" | "OR";
  roomBed: string;
  codeStatus: "FULL CODE" | "DNR";
  allergies: string[];
  admittedDate: string;
  daysAdmitted: number;
  admittingDiagnosis: string;
  reasonForHospitalization: string;
  attendingProvider: string;
  heightCm: number;
  weightKg: number;
  contactSummary: string;
  philhealthPin: string;
  ecewsStatus: "YES" | "MOCK_YES";
  ecewsTrackingRef: string;
  acrFirstCase: { code: string; desc: string; facilityCents: number; pfCents: number };
  capabilities: CapabilityVector;
  vitals7Day: VitalDayPoint[];
  encounters: {
    date: string;
    location: string;
    provider: string;
    type: string;
    summary: string;
    careEverywhereExternal?: boolean;
  }[];
  notes: {
    date: string;
    author: string;
    title: string;
    body: string;
    careEverywhereExternal?: boolean;
  }[];
  procedures: { date: string; name: string; summary: string }[];
  labs: { date: string; test: string; result: string; flag: "NORMAL" | "HIGH" | "LOW" }[];
  scans: { date: string; modality: string; impression: string }[];
  media: { date: string; title: string; kind: string }[];
  marOrders: MarOrderItem[];
  macroPresetLines: FlowsheetMacroLine[];
  brainTasks: BrainTask[];
  inBasketItems: InBasketItem[];
  spotlightMetrics: SpotlightMetric[];
}

export const HOSPITAL_WARDS: SamplePatient["wardCode"][] = [
  "M/S Ward 1",
  "M/S Ward 2",
  "M/S Ward 3",
  "ICU",
  "OB",
  "OR",
];

export const FLOWSHEET_INTERVALS = [
  "1min",
  "5min",
  "10min",
  "15min",
  "30min",
  "1Hr",
  "2Hr",
  "4Hr",
  "6Hr",
  "8Hr",
  "12Hr",
  "24Hr",
] as const;

export const PHILHEALTH_STAGED_MODULES: { key: string; label: string; state: RolloutState }[] = [
  { key: "philhealth.ecews", label: "eCEWS Eligibility", state: "STAGED_MOCK" },
  { key: "philhealth.cf4_xml", label: "CF4 Clinical XML", state: "STAGED_MOCK" },
  { key: "philhealth.eclaims", label: "eClaims Cipher Wrap", state: "STAGED_MOCK" },
  { key: "philhealth.eccsa", label: "eCCSA Cloud Upload", state: "STAGED_MOCK" },
  { key: "philhealth.acr_rates", label: "All Case Rates (ICD-10/RVS)", state: "STAGED_MOCK" },
  { key: "philhealth.yakap_v2", label: "YAKAP API 2.0", state: "STAGED_MOCK" },
];

export const SAMPLE_PATIENTS: SamplePatient[] = [
  {
    patientId: "11111111-1111-4111-8111-111111111001",
    mrn: "MRN-8849201",
    accountNo: "2026-44109",
    fullName: "Maria Elena Santos",
    initials: "MS",
    dob: "1986-04-12",
    ageYears: 40,
    legalSex: "F",
    wardCode: "M/S Ward 1",
    roomBed: "MS-1 Rm 104B",
    codeStatus: "FULL CODE",
    allergies: ["Penicillin (Anaphylaxis, Hives, Swelling) — Reviewed 12/09/26"],
    admittedDate: "2026-12-09",
    daysAdmitted: 5,
    admittingDiagnosis: "Community-Acquired Pneumonia (J15.9)",
    reasonForHospitalization:
      "Pt presented to ED with 3-day history of fever, productive cough with green sputum, and shortness of breath. CXR confirmed right lower lobe consolidation. Requires IV antibiotics and oxygen support.",
    attendingProvider: "Dr. Ricardo Reyes",
    heightCm: 165,
    weightKg: 68.4,
    contactSummary: "Spouse: Carlos Santos (+63-917-555-0142)",
    philhealthPin: "12-345678901-2",
    ecewsStatus: "MOCK_YES",
    ecewsTrackingRef: "ECEWS-MOCK-2026-00841",
    acrFirstCase: {
      code: "J15.9 (CAP II)",
      desc: "Pneumonia, Moderate-Risk",
      facilityCents: 1_050_000,
      pfCents: 450_000,
    },
    capabilities: { can_view: true, can_edit: true, can_delete: false, can_share: true },
    vitals7Day: [
      { date: "12/03", hr: 95, sbp: 145, dbp: 88, tempC: 38.2, spo2: 91, o2Note: "2L NC" },
      { date: "12/04", hr: 96, sbp: 145, dbp: 88, tempC: 37.9, spo2: 93, o2Note: "2L NC" },
      { date: "12/05", hr: 92, sbp: 128, dbp: 78, tempC: 37.2, spo2: 96, o2Note: "1L NC" },
      { date: "12/07", hr: 88, sbp: 128, dbp: 76, tempC: 36.9, spo2: 98, o2Note: "on room air" },
      { date: "12/09", hr: 82, sbp: 124, dbp: 76, tempC: 36.8, spo2: 98, o2Note: "on room air" },
    ],
    encounters: [
      {
        date: "12/09/2026",
        location: "M/S Ward 1",
        provider: "Dr. Ricardo Reyes",
        type: "Inpatient",
        summary: "Admitted for CAP; started cefTRIAXone IV + supportive O2.",
      },
      {
        date: "11/15/2026",
        location: "Cardiology Clinic",
        provider: "Dr. Sarah Lee",
        type: "Outpatient (External)",
        summary: "Baseline ECG normal sinus rhythm; BP controlled.",
        careEverywhereExternal: true,
      },
      {
        date: "05/22/2024",
        location: "Med Surge Ward 2",
        provider: "Dr. Mark Davis",
        type: "Inpatient (Discharged)",
        summary: "Laparoscopic appendectomy; uncomplicated recovery.",
      },
    ],
    notes: [
      {
        date: "12/09/2026",
        author: "Dr. Ricardo Reyes",
        title: "H/P Note — Inpatient Admission",
        body: "40 y/o female admitted with CAP (J15.9). Allergies: Penicillin (Anaphylaxis). Course: afebrile by hospital day 3.",
      },
      {
        date: "12/12/2026",
        author: "RN Elena Vance",
        title: "Nursing Progress & Shift Handoff",
        body: "Weaned to room air (SpO2 98%). IV site clean without erythema.",
      },
    ],
    procedures: [
      { date: "12/09/2026", name: "Portable Chest X-Ray (PA/Lat)", summary: "RLL infiltrate." },
      { date: "08/11/2025", name: "Colonoscopy (Screening)", summary: "Normal mucosa." },
    ],
    labs: [
      { date: "12/09/2026", test: "WBC Count", result: "14.2 x10^9/L", flag: "HIGH" },
      { date: "12/11/2026", test: "WBC Count", result: "8.9 x10^9/L", flag: "NORMAL" },
      { date: "12/11/2026", test: "Serum Creatinine", result: "0.82 mg/dL", flag: "NORMAL" },
    ],
    scans: [
      {
        date: "12/09/2026",
        modality: "CXR",
        impression: "Right lower lobe consolidation consistent with community-acquired pneumonia.",
      },
    ],
    media: [
      { date: "12/09/2026", title: "Signed Inpatient Consent & Data Privacy Form", kind: "PDF Scan" },
      { date: "12/09/2026", title: "PhilHealth eCEWS Mock Eligibility Slip", kind: "Staged Attachment" },
    ],
    marOrders: [
      {
        orderId: "ord-cef-1001",
        medicationTallman: "cefTRIAXone 1 g IVPB",
        doseAndRoute: "1 g IV q24h (Penicillin-allergy checked)",
        schedule: "08:00 AM",
        expectedBarcode: "RX-CEF-1G-LOT9",
        status: "OVERDUE",
        unitCostCents: 38500,
      },
      {
        orderId: "ord-azm-1002",
        medicationTallman: "azithroMYCIN 500 mg PO",
        doseAndRoute: "500 mg Tablet PO q24h",
        schedule: "12:00 PM",
        expectedBarcode: "RX-AZM-500-LOT4",
        status: "DUE",
        unitCostCents: 9500,
      },
    ],
    macroPresetLines: [
      { id: "m1", label: "Level of Consciousness", value: "Alert & Oriented x4", verified: false },
      { id: "m2", label: "Respiratory Effort", value: "Unlabored on room air", verified: false },
      { id: "m3", label: "Peripheral IV Site", value: "Right forearm 20G patent, no phlebitis", verified: false },
    ],
    brainTasks: [
      { id: "b1", hour: 8, category: "MED", label: "cefTRIAXone 1 g IVPB", status: "OVERDUE" },
      { id: "b2", hour: 9, category: "ASSESS", label: "Q4h Respiratory & SpO2 Check", status: "DONE" },
      { id: "b3", hour: 10, category: "LAB", label: "Repeat CBC / BMP Draw", status: "DUE" },
      { id: "b4", hour: 12, category: "MED", label: "azithroMYCIN 500 mg PO", status: "DUE" },
      { id: "b5", hour: 14, category: "WOUND", label: "PIV Site & Dressing Inspection", status: "DUE" },
    ],
    inBasketItems: [
      {
        id: "ib1",
        kind: "CRITICAL_LAB",
        title: "WBC 14.2 x10^9/L (High) — Maria Santos",
        detail: "Resulted from Beaker Lab; correlate with CAP antibiotic response.",
        urgent: true,
      },
      {
        id: "ib2",
        kind: "EPCS_COSIGN",
        title: "Second Sign Needed: Morphine Sulfate 2 mg IV PRN",
        detail: "Resident order awaiting Attending EPCS push-MFA cosign.",
        urgent: true,
      },
    ],
    spotlightMetrics: [
      { id: "creat", label: "Creatinine", latestValue: "0.82", unit: "mg/dL", flag: "NORMAL" },
      { id: "wbc", label: "WBC", latestValue: "8.9", unit: "x10^9/L", flag: "NORMAL" },
      { id: "spo2", label: "SpO2", latestValue: "98", unit: "%", flag: "NORMAL" },
      { id: "temp", label: "Temp", latestValue: "36.8", unit: "°C", flag: "NORMAL" },
      { id: "lactate", label: "Lactate", latestValue: "1.4", unit: "mmol/L", flag: "NORMAL" },
    ],
  },
  {
    patientId: "11111111-1111-4111-8111-111111111002",
    mrn: "MRN-8849315",
    accountNo: "2026-44218",
    fullName: "Mateo Cruz",
    initials: "MC",
    dob: "1972-09-21",
    ageYears: 54,
    legalSex: "M",
    wardCode: "ICU",
    roomBed: "ICU Bed 03",
    codeStatus: "FULL CODE",
    allergies: ["NKDA (No Known Drug Allergies)"],
    admittedDate: "2026-12-11",
    daysAdmitted: 3,
    admittingDiagnosis: "Acute Decompensated Heart Failure (I50.21)",
    reasonForHospitalization:
      "Dyspnea at rest with bilateral basilar crackles; started IV furosemide diuresis and strict I&O monitoring.",
    attendingProvider: "Dr. Sarah Lee",
    heightCm: 172,
    weightKg: 81.2,
    contactSummary: "Daughter: Ana Cruz (+63-918-555-0199)",
    philhealthPin: "09-876543210-1",
    ecewsStatus: "MOCK_YES",
    ecewsTrackingRef: "ECEWS-MOCK-2026-00912",
    acrFirstCase: {
      code: "I50.21",
      desc: "Acute Systolic Heart Failure",
      facilityCents: 1_100_000,
      pfCents: 470_000,
    },
    capabilities: { can_view: true, can_edit: true, can_delete: false, can_share: false },
    vitals7Day: [
      { date: "12/11", hr: 108, sbp: 158, dbp: 94, tempC: 36.7, spo2: 90, o2Note: "4L NC" },
      { date: "12/12", hr: 94, sbp: 142, dbp: 86, tempC: 36.6, spo2: 94, o2Note: "2L NC" },
      { date: "12/13", hr: 84, sbp: 132, dbp: 80, tempC: 36.6, spo2: 96, o2Note: "1L NC" },
    ],
    encounters: [
      {
        date: "12/11/2026",
        location: "ICU",
        provider: "Dr. Sarah Lee",
        type: "Inpatient",
        summary: "ICU admission for acute pulmonary edema; net -1.8 L diuresis achieved.",
      },
    ],
    notes: [
      {
        date: "12/11/2026",
        author: "Dr. Sarah Lee",
        title: "ICU Cardiology Consult",
        body: "Continue furosemide 40 mg IV q12h and monitor serum K+ closely.",
      },
    ],
    procedures: [{ date: "12/11/2026", name: "Transthoracic Echocardiogram", summary: "EF 38%." }],
    labs: [
      { date: "12/13/2026", test: "Serum Potassium", result: "3.9 mmol/L", flag: "NORMAL" },
      { date: "12/11/2026", test: "NT-proBNP", result: "3,420 pg/mL", flag: "HIGH" },
    ],
    scans: [{ date: "12/11/2026", modality: "CXR", impression: "Mild interstitial pulmonary edema." }],
    media: [{ date: "12/11/2026", title: "ICU Telemetry Strip Archive", kind: "ECG Strip" }],
    marOrders: [
      {
        orderId: "ord-fur-2001",
        medicationTallman: "furoSEMIDE 40 mg IVP",
        doseAndRoute: "40 mg IV Push q12h",
        schedule: "09:00 AM",
        expectedBarcode: "RX-FUR-40-LOT2",
        status: "DUE",
        unitCostCents: 6500,
      },
    ],
    macroPresetLines: [
      { id: "c1", label: "Telemetry Rhythm", value: "Normal Sinus Rhythm, no ectopy", verified: false },
      { id: "c2", label: "Edema Check", value: "Trace bilateral pedal edema (improved)", verified: false },
    ],
    brainTasks: [
      { id: "cb1", hour: 7, category: "ASSESS", label: "Strict I&O + Daily Weight", status: "DONE" },
      { id: "cb2", hour: 9, category: "MED", label: "furoSEMIDE 40 mg IVP", status: "DUE" },
      { id: "cb3", hour: 11, category: "LAB", label: "BMP (K+ / Creatinine)", status: "DUE" },
    ],
    inBasketItems: [
      {
        id: "ib3",
        kind: "CRITICAL_LAB",
        title: "NT-proBNP 3,420 pg/mL (High) — Mateo Cruz",
        detail: "Elevated heart failure biomarker; track diuresis response.",
        urgent: true,
      },
    ],
    spotlightMetrics: [
      { id: "bnp", label: "NT-proBNP", latestValue: "3,420", unit: "pg/mL", flag: "HIGH" },
      { id: "k", label: "Potassium", latestValue: "3.9", unit: "mmol/L", flag: "NORMAL" },
      { id: "spo2", label: "SpO2", latestValue: "96", unit: "%", flag: "NORMAL" },
      { id: "hr", label: "HR", latestValue: "84", unit: "bpm", flag: "NORMAL" },
    ],
  },
];
