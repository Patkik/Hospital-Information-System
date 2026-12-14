import type { SamplePatient, SpotlightMetric } from "../data/samplePatients";

export function toggleSpotlightMetric(
  pinnedIds: readonly string[],
  metricId: string,
  maxPinned = 4,
): string[] {
  if (pinnedIds.includes(metricId)) {
    return pinnedIds.filter((id) => id !== metricId);
  }
  if (pinnedIds.length >= maxPinned) {
    return [...pinnedIds];
  }
  return [...pinnedIds, metricId];
}

interface SpotlightBarProps {
  metrics: readonly SpotlightMetric[];
  pinnedIds: readonly string[];
  onTogglePin: (metricId: string) => void;
}

export function SpotlightBar({ metrics, pinnedIds, onTogglePin }: SpotlightBarProps) {
  const pinned = metrics.filter((m) => pinnedIds.includes(m.id));
  if (pinned.length === 0) return null;
  return (
    <div className="spotlight-bar" role="region" aria-label="Pinned Spotlight Critical Values">
      <strong>Spotlight:</strong>
      {pinned.map((m) => (
        <button
          key={m.id}
          type="button"
          className={m.flag === "NORMAL" ? "badge badge-info" : "badge badge-warn"}
          title="Click to unpin from Spotlight"
          onClick={() => onTogglePin(m.id)}
        >
          {m.label}: <span className="tabular-nums">{m.latestValue}</span> {m.unit} ×
        </button>
      ))}
    </div>
  );
}

export function SynopsisTimeline({
  patient,
  pinnedIds,
  onTogglePin,
}: {
  patient: SamplePatient;
  pinnedIds: readonly string[];
  onTogglePin: (metricId: string) => void;
}) {
  return (
    <div className="summary-stack">
      <div className="card-box">
        <h4>Spotlight Pinning (Pin up to 4 Critical Labs/Vitals to Fixed Header)</h4>
        <div className="btn-group">
          {patient.spotlightMetrics.map((m) => {
            const active = pinnedIds.includes(m.id);
            return (
              <button
                key={m.id}
                type="button"
                className={active ? "pill pill-active" : "pill"}
                onClick={() => onTogglePin(m.id)}
              >
                {active ? "★ Pinned:" : "+ Pin:"} {m.label} ({m.latestValue} {m.unit})
              </button>
            );
          })}
        </div>
      </div>

      <div className="card-box">
        <h4>Synopsis — Unified Longitudinal Vitals, Labs &amp; Medication Timeline</h4>
        <table className="data-table">
          <thead>
            <tr>
              <th>Date / Time</th>
              <th>Domain</th>
              <th>Observation / Drug</th>
              <th>Value / Status</th>
            </tr>
          </thead>
          <tbody>
            {patient.vitals7Day.map((v) => (
              <tr key={`syn-v-${v.date}`}>
                <td>{v.date}</td>
                <td>Vitals</td>
                <td>HR / BP / SpO2 / Temp</td>
                <td>
                  HR {v.hr} • BP {v.sbp}/{v.dbp} • SpO2 {v.spo2}% ({v.o2Note}) • {v.tempC.toFixed(1)}°C
                </td>
              </tr>
            ))}
            {patient.labs.map((l) => (
              <tr key={`syn-l-${l.date}-${l.test}`}>
                <td>{l.date}</td>
                <td>Lab</td>
                <td>{l.test}</td>
                <td>
                  {l.result} ({l.flag})
                </td>
              </tr>
            ))}
            {patient.marOrders.map((m) => (
              <tr key={`syn-m-${m.orderId}`}>
                <td>{m.schedule}</td>
                <td>Medication</td>
                <td className="tallman-drug">{m.medicationTallman}</td>
                <td>
                  {m.doseAndRoute} [{m.status}]
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
