import { useState } from "react";
import type { SamplePatient } from "../data/samplePatients";

export type MedRecDisposition = "PENDING" | "CONTINUE" | "MODIFY" | "DISCONTINUE" | "AUTO_DC";

export interface MedRecItem {
  id: string;
  name: string;
  origin: "HOME" | "INPATIENT";
  disposition: MedRecDisposition;
}

export function canFinalizeMedRec(items: readonly MedRecItem[]): {
  allowed: boolean;
  pendingCount: number;
} {
  const pendingCount = items.filter(
    (m) => m.origin === "HOME" && m.disposition === "PENDING",
  ).length;
  return { allowed: pendingCount === 0, pendingCount };
}

export function validatePointerLink(
  cptCode: string,
  modifier: string,
  icd10Codes: readonly string[],
): { valid: boolean; reason: string } {
  if (!cptCode.trim()) {
    return { valid: false, reason: "CPT/HCPCS code is required." };
  }
  const mod = modifier.trim();
  if (mod.length > 0 && !/^[A-Za-z0-9]{2}$/.test(mod)) {
    return { valid: false, reason: "CPT modifier must be exactly 2 alphanumeric characters." };
  }
  if (icd10Codes.filter((c) => c.trim().length > 0).length === 0) {
    return { valid: false, reason: "Link at least one ICD-10-CM diagnosis pointer." };
  }
  return { valid: true, reason: "Medical necessity pointer link valid." };
}

export function buildAvsSummaryText(
  patientName: string,
  mrn: string,
  meds: readonly MedRecItem[],
): string {
  const lines = meds.map((m) => `- ${m.disposition}: ${m.name}`);
  return [
    `AFTER VISIT SUMMARY (AVS) — ${patientName} (${mrn})`,
    "Reconciled Medications:",
    ...lines,
    "Warning Signs: Return to Emergency Department for fever > 38.5°C, chest pain, or SpO2 < 92%.",
  ].join("\n");
}

function formatCentavos(cents: number): string {
  return `PHP ${(cents / 100).toLocaleString("en-PH", {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  })}`;
}

function buildInitialMedRecItems(patient: SamplePatient): MedRecItem[] {
  const homeMedName = patient.acrFirstCase.code.startsWith("I50")
    ? "carvedilol 12.5 mg PO BID"
    : "metFORMIN 500 mg PO BID";
  const inpatientItems: MedRecItem[] = patient.marOrders.map((order, idx) => ({
    id: `in-${order.orderId}-${idx}`,
    name: order.medicationTallman,
    origin: "INPATIENT",
    disposition: "AUTO_DC",
  }));
  return [
    { id: `hm-${patient.patientId}`, name: homeMedName, origin: "HOME", disposition: "PENDING" },
    ...inpatientItems,
  ];
}

export function HandoffRcmPanel({
  patient,
  canEdit,
  shiftHours,
  onStatusBanner,
}: {
  patient: SamplePatient;
  canEdit: boolean;
  shiftHours: 8 | 12;
  onStatusBanner: (msg: string) => void;
}) {
  const [meds, setMeds] = useState<MedRecItem[]>(() => buildInitialMedRecItems(patient));
  const [cptCode, setCptCode] = useState(
    patient.wardCode === "ICU" ? "99291" : "99223",
  );
  const [cptModifier, setCptModifier] = useState("25");
  const [icdPointerInput, setIcdPointerInput] = useState(patient.acrFirstCase.code);
  const [avsText, setAvsText] = useState("");

  const medRecCheck = canFinalizeMedRec(meds);
  const pointerCheck = validatePointerLink(
    cptCode,
    cptModifier,
    icdPointerInput.split(",").map((s) => s.trim()),
  );
  const marChargeCents = patient.marOrders.reduce((acc, o) => acc + o.unitCostCents, 0);
  const roomChargeCents = patient.daysAdmitted * 350_000;
  const totalAccountCents = marChargeCents + roomChargeCents;

  return (
    <div className="summary-stack" style={{ marginTop: "12px" }}>
      {/* Audited 12-Hour Nursing Handoff */}
      <div className="card-box">
        <div className="row-between">
          <h4>Audited {shiftHours}-Hour Nursing Handoff (Permanent Sign-Out Record)</h4>
          <button
            type="button"
            className="btn-primary"
            disabled={!canEdit}
            onClick={() =>
              onStatusBanner(
                `Audited ${shiftHours}h nursing handoff committed for ${patient.mrn}.`,
              )
            }
          >
            Commit Audited Handoff
          </button>
        </div>
        <p className="muted">
          Latest Vitals:{" "}
          {patient.vitals7Day[patient.vitals7Day.length - 1]
            ? `HR ${patient.vitals7Day[patient.vitals7Day.length - 1].hr} • BP ${patient.vitals7Day[patient.vitals7Day.length - 1].sbp}/${patient.vitals7Day[patient.vitals7Day.length - 1].dbp} • SpO2 ${patient.vitals7Day[patient.vitals7Day.length - 1].spo2}%`
            : "Pending"}{" "}
          | Active Labs: {patient.labs.length} | Allergies: {patient.allergies.join("; ")}
        </p>
      </div>

      {/* Discharge MedRec & AVS */}
      <div className="card-box">
        <h4>Post-Op &amp; Discharge MedRec + After Visit Summary (AVS)</h4>
        <table className="data-table">
          <thead>
            <tr>
              <th>Medication</th>
              <th>Source</th>
              <th>Disposition</th>
            </tr>
          </thead>
          <tbody>
            {meds.map((m) => (
              <tr key={m.id}>
                <td className="tallman-drug">{m.name}</td>
                <td>{m.origin}</td>
                <td>
                  {m.origin === "INPATIENT" ? (
                    <span className="badge badge-info">✓ AUTO_DC (Inpatient IV)</span>
                  ) : (
                    <select
                      aria-label={`Disposition for ${m.name}`}
                      value={m.disposition}
                      disabled={!canEdit}
                      onChange={(e) => {
                        const val = e.target.value as MedRecDisposition;
                        setMeds((prev) =>
                          prev.map((x) => (x.id === m.id ? { ...x, disposition: val } : x)),
                        );
                      }}
                    >
                      <option value="PENDING">PENDING (Must Reconcile)</option>
                      <option value="CONTINUE">CONTINUE</option>
                      <option value="MODIFY">MODIFY</option>
                      <option value="DISCONTINUE">DISCONTINUE</option>
                    </select>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        <div className="btn-group" style={{ marginTop: "8px" }}>
          <button
            type="button"
            className="btn-primary"
            disabled={!canEdit || !medRecCheck.allowed}
            onClick={() => {
              const doc = buildAvsSummaryText(patient.fullName, patient.mrn, meds);
              setAvsText(doc);
              onStatusBanner(`Discharge MedRec finalized & AVS generated for ${patient.mrn}.`);
            }}
          >
            {medRecCheck.allowed
              ? "Finalize Discharge MedRec & Generate AVS"
              : `🔒 Reconcile ${medRecCheck.pendingCount} Pending Home Med(s)`}
          </button>
        </div>
        {avsText && (
          <pre className="zpl-box" style={{ marginTop: "8px" }}>
            {avsText}
          </pre>
        )}
      </div>

      {/* Whole Account Review & Diagnosis Pointer Linking */}
      <div className="card-box">
        <div className="row-between">
          <h4>Whole Account Review (Acct# {patient.accountNo})</h4>
          <span className="badge badge-info tabular-nums">
            Total Charges: {formatCentavos(totalAccountCents)}
          </span>
        </div>
        <p className="muted tabular-nums">
          Room &amp; Board ({patient.daysAdmitted}d): {formatCentavos(roomChargeCents)} • MAR Drug
          Rollup: {formatCentavos(marChargeCents)}
        </p>
        <div className="form-grid">
          <label>
            CPT / HCPCS Procedure
            <input value={cptCode} onChange={(e) => setCptCode(e.target.value)} />
          </label>
          <label>
            2-Digit CPT Modifier
            <input value={cptModifier} onChange={(e) => setCptModifier(e.target.value)} />
          </label>
          <label>
            Linked ICD-10-CM Pointers
            <input value={icdPointerInput} onChange={(e) => setIcdPointerInput(e.target.value)} />
          </label>
        </div>
        <div className="row-between">
          <span className={pointerCheck.valid ? "badge badge-info" : "badge badge-alert"}>
            {pointerCheck.valid ? `✓ ${pointerCheck.reason}` : `⚠ ${pointerCheck.reason}`}
          </span>
          <button
            type="button"
            className="btn-primary"
            disabled={!canEdit || !pointerCheck.valid}
            onClick={() =>
              onStatusBanner(
                `Diagnosis Pointer linked: CPT ${cptCode}-${cptModifier} -> ${icdPointerInput} on ${patient.accountNo}.`,
              )
            }
          >
            Link Diagnosis Pointers
          </button>
        </div>
      </div>
    </div>
  );
}
