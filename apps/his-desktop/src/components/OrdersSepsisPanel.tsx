import { useState } from "react";

export type OrderDepartment =
  | "Pharmacy"
  | "Lab (Beaker)"
  | "Imaging (Radiant)"
  | "Dietary"
  | "Nursing";

export type SpecimenStage =
  | "OrderPlaced"
  | "SpecimenCollected"
  | "StickerLabelPrinted"
  | "LabProcessing"
  | "Resulted";

export interface PresetCatalogItem {
  code: string;
  label: string;
  department: OrderDepartment;
  dosageForm: string;
  routeFreq: string;
  controlledSubstance: boolean;
}

export const PRESET_ORDER_CATALOG: PresetCatalogItem[] = [
  {
    code: "MED-CEF-1G",
    label: "cefTRIAXone 1 g IVPB",
    department: "Pharmacy",
    dosageForm: "IV Solution",
    routeFreq: "IV q24h",
    controlledSubstance: false,
  },
  {
    code: "MED-MOR-2MG",
    label: "MORPHine Sulfate 2 mg IV (EPCS)",
    department: "Pharmacy",
    dosageForm: "IV Push",
    routeFreq: "IV q4h PRN Severe Pain",
    controlledSubstance: true,
  },
  {
    code: "LAB-CBC-DIFF",
    label: "CBC with Differential",
    department: "Lab (Beaker)",
    dosageForm: "Whole Blood EDTA",
    routeFreq: "STAT",
    controlledSubstance: false,
  },
  {
    code: "IMG-CXR-PA",
    label: "Portable Chest X-Ray (PA/Lat)",
    department: "Imaging (Radiant)",
    dosageForm: "Radiograph",
    routeFreq: "Once",
    controlledSubstance: false,
  },
  {
    code: "DIET-CARD-1500",
    label: "Low-Sodium Cardiac Diet + 1,500 mL Fluid Restriction",
    department: "Dietary",
    dosageForm: "Therapeutic Diet",
    routeFreq: "Continuous",
    controlledSubstance: false,
  },
];

const SPECIMEN_ORDER: SpecimenStage[] = [
  "OrderPlaced",
  "SpecimenCollected",
  "StickerLabelPrinted",
  "LabProcessing",
  "Resulted",
];

export function nextSpecimenStage(current: SpecimenStage): SpecimenStage {
  const idx = SPECIMEN_ORDER.indexOf(current);
  if (idx === -1 || idx >= SPECIMEN_ORDER.length - 1) return "Resulted";
  return SPECIMEN_ORDER[idx + 1];
}

export function evaluateSepsisOpaLocal(vitals: {
  lactateMmol: number;
  tempC: number;
  hrBpm: number;
  sbpMmhg: number;
  wbcCount: number;
}): {
  triggered: boolean;
  sirsCount: number;
  bundleName: "SEPSIS_3HR_BUNDLE" | "ROUTINE_MONITORING";
} {
  let sirsCount = 0;
  if (vitals.tempC >= 38.0 || vitals.tempC <= 36.0) sirsCount += 1;
  if (vitals.hrBpm > 90) sirsCount += 1;
  if (vitals.wbcCount > 12.0 || vitals.wbcCount < 4.0) sirsCount += 1;
  const organDysfunction = vitals.lactateMmol >= 2.0 || vitals.sbpMmhg < 90;
  const triggered = sirsCount >= 2 && organDysfunction;
  return {
    triggered,
    sirsCount,
    bundleName: triggered ? "SEPSIS_3HR_BUNDLE" : "ROUTINE_MONITORING",
  };
}

interface OrdersSepsisPanelProps {
  patientMrn: string;
  canEdit: boolean;
  onPreviewZpl: (summary: string) => void;
  zplPreview: string;
  onStatusBanner: (msg: string) => void;
}

export function OrdersSepsisPanel({
  patientMrn,
  canEdit,
  onPreviewZpl,
  zplPreview,
  onStatusBanner,
}: OrdersSepsisPanelProps) {
  const [deptFilter, setDeptFilter] = useState<OrderDepartment | "ALL">("ALL");
  const [placedOrders, setPlacedOrders] = useState<PresetCatalogItem[]>([
    PRESET_ORDER_CATALOG[2],
    PRESET_ORDER_CATALOG[4],
  ]);
  const [specimenStage, setSpecimenStage] = useState<SpecimenStage>("OrderPlaced");
  const [hasDea, setHasDea] = useState(false);
  const [pushMfaOk, setPushMfaOk] = useState(true);

  const [lactate, setLactate] = useState(2.4);
  const [tempC, setTempC] = useState(38.4);
  const [hrBpm, setHrBpm] = useState(106);
  const [sbpMmhg, setSbpMmhg] = useState(88);
  const [wbcCount, setWbcCount] = useState(14.2);

  const sepsisEval = evaluateSepsisOpaLocal({
    lactateMmol: lactate,
    tempC,
    hrBpm,
    sbpMmhg,
    wbcCount,
  });

  const visibleCatalog =
    deptFilter === "ALL"
      ? PRESET_ORDER_CATALOG
      : PRESET_ORDER_CATALOG.filter((c) => c.department === deptFilter);

  const handlePlaceOrder = (item: PresetCatalogItem) => {
    if (!canEdit) return;
    if (item.controlledSubstance && !pushMfaOk) {
      onStatusBanner("Blocked: EPCS controlled substance requires Imprivata Push MFA approval.");
      return;
    }
    setPlacedOrders((prev) => [...prev, item]);
    if (item.controlledSubstance && !hasDea) {
      onStatusBanner(
        `EPCS routed ${item.label} to Attending InBasket: Second Sign Needed (no DEA).`,
      );
    } else {
      onStatusBanner(`Routed preset order ${item.label} to ${item.department} for ${patientMrn}.`);
    }
  };

  return (
    <section className="panel">
      <div className="row-between">
        <h3>Orders, Multi-Dept Routing, Beaker Lab Lifecycle &amp; Sepsis OPA</h3>
        <div className="btn-group">
          {(["ALL", "Pharmacy", "Lab (Beaker)", "Imaging (Radiant)", "Dietary", "Nursing"] as const).map(
            (d) => (
              <button
                key={d}
                type="button"
                className={deptFilter === d ? "pill pill-active" : "pill"}
                onClick={() => setDeptFilter(d)}
              >
                {d}
              </button>
            ),
          )}
        </div>
      </div>

      {/* Sepsis OPA + Deterioration Index Card */}
      <div className={sepsisEval.triggered ? "allergy-box allergy-alert" : "card-box"}>
        <div className="row-between">
          <strong>
            {sepsisEval.triggered
              ? `⚠ Sepsis OPA Triggered — Time Zero (${sepsisEval.bundleName})`
              : "✓ Sepsis OPA & Deterioration Index Monitor"}
          </strong>
          <span className={sepsisEval.triggered ? "badge badge-alert" : "badge badge-info"}>
            SIRS {sepsisEval.sirsCount}/3 • Lactate {lactate.toFixed(1)} mmol/L
          </span>
        </div>
        <div className="form-grid">
          <label>
            Lactate (mmol/L)
            <input
              type="number"
              step="0.1"
              value={lactate}
              onChange={(e) => setLactate(Number(e.target.value) || 0)}
            />
          </label>
          <label>
            Temp (°C)
            <input
              type="number"
              step="0.1"
              value={tempC}
              onChange={(e) => setTempC(Number(e.target.value) || 0)}
            />
          </label>
          <label>
            HR (bpm)
            <input
              type="number"
              value={hrBpm}
              onChange={(e) => setHrBpm(Number(e.target.value) || 0)}
            />
          </label>
          <label>
            SBP (mmHg)
            <input
              type="number"
              value={sbpMmhg}
              onChange={(e) => setSbpMmhg(Number(e.target.value) || 0)}
            />
          </label>
          <label>
            WBC (x10^9/L)
            <input
              type="number"
              step="0.1"
              value={wbcCount}
              onChange={(e) => setWbcCount(Number(e.target.value) || 0)}
            />
          </label>
        </div>
      </div>

      {/* Preset Catalog + EPCS Controls */}
      <div className="card-box">
        <div className="row-between">
          <h4>Preset Order &amp; Medication Catalog (Zero Free-Text Ambiguity)</h4>
          <div className="btn-group">
            <label className="ward-label">
              <input type="checkbox" checked={pushMfaOk} onChange={(e) => setPushMfaOk(e.target.checked)} />
              EPCS Push MFA Verified
            </label>
            <label className="ward-label">
              <input type="checkbox" checked={hasDea} onChange={(e) => setHasDea(e.target.checked)} />
              Prescriber DEA Active
            </label>
          </div>
        </div>
        <table className="data-table">
          <thead>
            <tr>
              <th>Code</th>
              <th>Preset Order</th>
              <th>Department</th>
              <th>Form / Route</th>
              <th>Action</th>
            </tr>
          </thead>
          <tbody>
            {visibleCatalog.map((item) => (
              <tr key={item.code}>
                <td>{item.code}</td>
                <td className="tallman-drug">{item.label}</td>
                <td>{item.department}</td>
                <td>
                  {item.dosageForm} • {item.routeFreq}
                </td>
                <td>
                  <button
                    type="button"
                    className="btn-primary"
                    disabled={!canEdit}
                    onClick={() => handlePlaceOrder(item)}
                  >
                    Place &amp; Route Order
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      {/* Lab Specimen Lifecycle Stepper + Dietary View */}
      <div className="sticky-grid">
        <div className="card-box">
          <h4>Beaker Lab Specimen Lifecycle</h4>
          <div className="badge-row">
            {SPECIMEN_ORDER.map((stage) => (
              <span
                key={stage}
                className={stage === specimenStage ? "badge badge-warn" : "badge badge-info"}
              >
                {stage}
              </span>
            ))}
          </div>
          <div className="btn-group" style={{ marginTop: "8px" }}>
            <button
              type="button"
              className="btn-primary"
              disabled={!canEdit || specimenStage === "Resulted"}
              onClick={() => {
                const next = nextSpecimenStage(specimenStage);
                setSpecimenStage(next);
                onStatusBanner(`Lab specimen advanced to ${next} for ${patientMrn}.`);
              }}
            >
              Advance Specimen Stage
            </button>
            <button
              type="button"
              className="btn-secondary"
              disabled={!canEdit}
              onClick={() => onPreviewZpl("CBC w/ Diff [LAB] — Stat Venipuncture")}
            >
              Print Specimen ZPL Label
            </button>
          </div>
        </div>

        <div className="card-box">
          <h4>Dietary &amp; Active Routed Orders ({placedOrders.length})</h4>
          <ul className="plain-list">
            {placedOrders.map((o, idx) => (
              <li key={`${o.code}-${idx}`}>
                <span className="badge badge-info">{o.department}</span> {o.label} ({o.routeFreq})
              </li>
            ))}
          </ul>
        </div>
      </div>

      {zplPreview && (
        <pre className="zpl-box" aria-label="Specimen Thermal Label ZPL">
          {zplPreview}
        </pre>
      )}
    </section>
  );
}
