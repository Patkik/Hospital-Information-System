import { useState } from "react";
import { HOSPITAL_WARDS, type SamplePatient } from "../data/samplePatients";
import { signOutCapabilities, type CapabilityVector } from "../domain/clinicalSafety";

export type RosterScope = "FULL_WARD" | "MY_OWN_LIST";

export function computeDeteriorationIndex(vitals: {
  hrBpm: number;
  sbpMmhg: number;
  spo2Pct: number;
  tempC: number;
}): { score: number; acuity: "LOW_RISK" | "MODERATE_RISK" | "HIGH_RISK" } {
  let score = 10;
  if (vitals.hrBpm < 50 || vitals.hrBpm > 110) score += 20;
  else if (vitals.hrBpm > 95) score += 10;
  if (vitals.sbpMmhg < 90) score += 25;
  else if (vitals.sbpMmhg < 100) score += 10;
  if (vitals.spo2Pct < 92) score += 25;
  else if (vitals.spo2Pct < 95) score += 12;
  if (vitals.tempC >= 38.5 || vitals.tempC <= 35.5) score += 10;
  const bounded = Math.min(100, score);
  const acuity =
    bounded >= 50 ? "HIGH_RISK" : bounded >= 30 ? "MODERATE_RISK" : "LOW_RISK";
  return { score: bounded, acuity };
}

export function filterWardRoster(
  patients: readonly SamplePatient[],
  opts: {
    wardCode: SamplePatient["wardCode"];
    scope: RosterScope;
    claimedPatientIds: ReadonlySet<string>;
  },
): SamplePatient[] {
  return patients.filter((p) => {
    if (opts.scope === "MY_OWN_LIST") {
      return opts.claimedPatientIds.has(p.patientId);
    }
    return p.wardCode === opts.wardCode;
  });
}

export function resolveCapabilitiesAfterSignOut(
  _previous: CapabilityVector,
): CapabilityVector {
  return signOutCapabilities();
}

interface PatientListWorkspaceProps {
  patients: readonly SamplePatient[];
  selectedWard: SamplePatient["wardCode"];
  onSelectWard: (ward: SamplePatient["wardCode"]) => void;
  claimedPatientIds: ReadonlySet<string>;
  onToggleClaimPatient: (patientId: string) => void;
  onOpenPatientChart: (patient: SamplePatient) => void;
  onClose: () => void;
}

export function PatientListWorkspace({
  patients,
  selectedWard,
  onSelectWard,
  claimedPatientIds,
  onToggleClaimPatient,
  onOpenPatientChart,
  onClose,
}: PatientListWorkspaceProps) {
  const [scope, setScope] = useState<RosterScope>("FULL_WARD");
  const [focusedPatientId, setFocusedPatientId] = useState<string>(
    patients[0]?.patientId ?? "",
  );

  const visibleRows = filterWardRoster(patients, {
    wardCode: selectedWard,
    scope,
    claimedPatientIds,
  });

  const focusedPatient =
    visibleRows.find((p) => p.patientId === focusedPatientId) ??
    visibleRows[0] ??
    null;

  return (
    <section className="panel roster-panel" aria-label="Epic 4-Pane Ward Patient List">
      <div className="row-between">
        <div>
          <h3>Screen A: 4-Pane Patient List — {selectedWard}</h3>
          <span className="muted">
            Directory • Full Ward vs. My Own List • Summary Report • Clinical Radar
          </span>
        </div>
        <div className="btn-group">
          <button
            type="button"
            className={scope === "FULL_WARD" ? "pill pill-active" : "pill"}
            onClick={() => setScope("FULL_WARD")}
          >
            Full Ward ({patients.filter((p) => p.wardCode === selectedWard).length})
          </button>
          <button
            type="button"
            className={scope === "MY_OWN_LIST" ? "pill pill-active" : "pill"}
            onClick={() => setScope("MY_OWN_LIST")}
          >
            My Own List ({claimedPatientIds.size})
          </button>
          <button type="button" className="btn-link" onClick={onClose}>
            Close Roster
          </button>
        </div>
      </div>

      <div className="four-pane-roster">
        {/* Pane 1: Unit Directory */}
        <aside className="card-box pane-directory" aria-label="Unit Directory">
          <h4>1. Unit Directory</h4>
          <ul className="plain-list">
            {HOSPITAL_WARDS.map((ward) => {
              const count = patients.filter((p) => p.wardCode === ward).length;
              return (
                <li key={ward}>
                  <button
                    type="button"
                    className={selectedWard === ward ? "pill pill-active" : "pill"}
                    onClick={() => onSelectWard(ward)}
                  >
                    {ward} ({count})
                  </button>
                </li>
              );
            })}
          </ul>
        </aside>

        {/* Pane 2: Center Roster + Pane 3: Quick Summary Report */}
        <div className="pane-center-stack">
          <div className="card-box">
            <h4>2. Patient Roster ({scope === "FULL_WARD" ? "Full Ward" : "My Own List"})</h4>
            <table className="data-table">
              <thead>
                <tr>
                  <th>Room / Bed</th>
                  <th>Patient / MRN</th>
                  <th>Age / Sex</th>
                  <th>Diagnosis</th>
                  <th>Provider</th>
                  <th>Code</th>
                  <th>Shift Claim &amp; Chart</th>
                </tr>
              </thead>
              <tbody>
                {visibleRows.length === 0 ? (
                  <tr>
                    <td colSpan={7}>
                      No patients currently claimed in this view. Switch to Full Ward or click Sign
                      In on a patient row.
                    </td>
                  </tr>
                ) : (
                  visibleRows.map((p) => {
                    const isClaimed = claimedPatientIds.has(p.patientId);
                    return (
                      <tr
                        key={p.patientId}
                        onClick={() => setFocusedPatientId(p.patientId)}
                      >
                        <td>{p.roomBed}</td>
                        <td>
                          <strong>{p.fullName}</strong>
                          <div className="muted tabular-nums">{p.mrn}</div>
                        </td>
                        <td>
                          {p.ageYears}y / {p.legalSex}
                        </td>
                        <td>{p.admittingDiagnosis}</td>
                        <td>{p.attendingProvider}</td>
                        <td>{p.codeStatus}</td>
                        <td>
                          <div className="btn-group">
                            <button
                              type="button"
                              className={isClaimed ? "btn-signout" : "btn-signin"}
                              onClick={(e) => {
                                e.stopPropagation();
                                onToggleClaimPatient(p.patientId);
                              }}
                            >
                              {isClaimed ? "Sign Out Pt" : "Sign In Pt"}
                            </button>
                            <button
                              type="button"
                              className="btn-primary"
                              onClick={(e) => {
                                e.stopPropagation();
                                onOpenPatientChart(p);
                              }}
                            >
                              Open Chart
                            </button>
                          </div>
                        </td>
                      </tr>
                    );
                  })
                )}
              </tbody>
            </table>
          </div>

          {focusedPatient ? (
            <div className="card-box" aria-label="Quick Summary Report Pane">
              <div className="row-between">
                <h4>3. Summary Report — {focusedPatient.fullName}</h4>
                <span className="badge badge-info">{focusedPatient.accountNo}</span>
              </div>
              <p>
                <strong>Reason:</strong> {focusedPatient.reasonForHospitalization}
              </p>
              <p className="muted">
                Allergies: {focusedPatient.allergies.join(", ")} • Latest SpO2:{" "}
                {focusedPatient.vitals7Day[focusedPatient.vitals7Day.length - 1]?.spo2 ?? "—"}%
              </p>
            </div>
          ) : (
            <div className="card-box" aria-label="Quick Summary Report Pane">
              <h4>3. Summary Report</h4>
              <p className="muted">No patient selected in the active roster scope.</p>
            </div>
          )}
        </div>

        {/* Pane 4: Clinical Radar (At-a-Glance Visual Glyphs per PMC7011453) */}
        <aside className="card-box pane-radar" aria-label="Clinical Acuity Radar">
          <h4>4. Clinical Radar ({selectedWard})</h4>
          <div className="summary-stack">
            {patients
              .filter((p) => p.wardCode === selectedWard)
              .map((p) => {
                const overdueCount = p.marOrders.filter((m) => m.status === "OVERDUE").length;
                const abnormalLabs = p.labs.filter((l) => l.flag !== "NORMAL").length;
                const latestVital = p.vitals7Day[p.vitals7Day.length - 1];
                const hypoxemic = latestVital ? latestVital.spo2 < 94 : false;
                const di = latestVital
                  ? computeDeteriorationIndex({
                      hrBpm: latestVital.hr,
                      sbpMmhg: latestVital.sbp,
                      spo2Pct: latestVital.spo2,
                      tempC: latestVital.tempC,
                    })
                  : { score: 10, acuity: "LOW_RISK" as const };
                return (
                  <div key={`radar-${p.patientId}`} className="radar-card">
                    <div className="row-between">
                      <strong>{p.fullName}</strong>
                      <span className="muted">{p.roomBed}</span>
                    </div>
                    <div className="badge-row">
                      <span
                        className={
                          di.acuity === "HIGH_RISK"
                            ? "badge badge-alert"
                            : di.acuity === "MODERATE_RISK"
                              ? "badge badge-warn"
                              : "badge badge-info"
                        }
                      >
                        DI {di.score} ({di.acuity.replace("_", " ")})
                      </span>
                      <span className={overdueCount > 0 ? "badge badge-alert" : "badge badge-info"}>
                        {overdueCount > 0 ? `⚠ ${overdueCount} OVERDUE MAR` : "✓ MAR Current"}
                      </span>
                      <span className={abnormalLabs > 0 ? "badge badge-warn" : "badge badge-info"}>
                        {abnormalLabs > 0 ? `▲ ${abnormalLabs} Abn Lab` : "✓ Labs OK"}
                      </span>
                      <span className={hypoxemic ? "badge badge-alert" : "badge badge-info"}>
                        {latestVital ? `SpO2 ${latestVital.spo2}%` : "SpO2 —"}
                      </span>
                    </div>
                  </div>
                );
              })}
          </div>
        </aside>
      </div>
    </section>
  );
}
