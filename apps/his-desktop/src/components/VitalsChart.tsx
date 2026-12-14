import { buildVitalTracks } from "../domain/displayScenario";
import type { VitalDayPoint } from "../data/samplePatients";

export function VitalsChart({ points }: { points: VitalDayPoint[] }) {
  const tracks = buildVitalTracks(points);
  const width = 560;
  const trackH = 74;
  const padX = 52;
  const padY = 12;
  const plotW = width - padX * 2;

  const xFor = (idx: number, count: number) =>
    count <= 1 ? padX + plotW / 2 : padX + (idx / (count - 1)) * plotW;

  const yFor = (val: number, min: number, max: number) => {
    const clamped = Math.min(max, Math.max(min, val));
    return padY + (trackH - padY * 2) - ((clamped - min) / (max - min)) * (trackH - padY * 2);
  };

  return (
    <div className="vitals-chart-wrap">
      <div className="vitals-legend" aria-label="Color-blind-safe Synchronized Vitals Legend">
        {tracks.map((track) => {
          const latest = track.points[track.points.length - 1];
          return (
            <span key={track.id} className="vitals-legend-pill">
              <span aria-hidden="true">{track.symbol}</span> {track.label}:{" "}
              <strong className="tabular-nums">
                {latest ? `${latest.displayValue} ${track.unit}` : "—"}
              </strong>
            </span>
          );
        })}
      </div>

      <div className="vitals-tracks-stack">
        {tracks.map((track) => {
          const yBandTop = yFor(track.normalRange[1], track.domainMin, track.domainMax);
          const yBandBottom = yFor(track.normalRange[0], track.domainMin, track.domainMax);
          const path = track.points
            .map((pt, i) => {
              const x = xFor(i, track.points.length).toFixed(1);
              const y = yFor(pt.value, track.domainMin, track.domainMax).toFixed(1);
              return `${i === 0 ? "M" : "L"} ${x} ${y}`;
            })
            .join(" ");

          return (
            <div key={track.id} className="vitals-track-row">
              <div className="vitals-track-header">
                <span>
                  <span aria-hidden="true">{track.symbol}</span> <strong>{track.label}</strong>{" "}
                  <span className="muted">
                    (Ref: {track.normalRange[0]}–{track.normalRange[1]} {track.unit})
                  </span>
                </span>
              </div>
              <svg
                viewBox={`0 0 ${width} ${trackH}`}
                className="vitals-svg"
                role="img"
                aria-label={`${track.label} trend`}
              >
                <rect
                  x={padX}
                  y={yBandTop}
                  width={plotW}
                  height={Math.max(2, yBandBottom - yBandTop)}
                  fill="var(--chart-band-fill)"
                />
                <line
                  x1={padX}
                  y1={yBandTop}
                  x2={width - padX}
                  y2={yBandTop}
                  stroke="var(--chart-grid-line)"
                  strokeDasharray="2 2"
                />
                <line
                  x1={padX}
                  y1={yBandBottom}
                  x2={width - padX}
                  y2={yBandBottom}
                  stroke="var(--chart-grid-line)"
                  strokeDasharray="2 2"
                />

                <path
                  d={path}
                  fill="none"
                  stroke={track.stroke}
                  strokeWidth="2.4"
                  strokeDasharray={track.dashed}
                />

                {track.points.map((pt, i) => {
                  const x = xFor(i, track.points.length);
                  const y = yFor(pt.value, track.domainMin, track.domainMax);
                  return (
                    <g key={`${track.id}-${pt.date}`}>
                      <circle
                        cx={x}
                        cy={y}
                        r={pt.outOfRange ? "4.2" : "3.2"}
                        fill={pt.outOfRange ? "#d97706" : track.stroke}
                      />
                      <text
                        x={x}
                        y={Math.max(11, y - 6)}
                        textAnchor="middle"
                        fontSize="11"
                        fontWeight={pt.outOfRange ? "700" : "600"}
                        fill="var(--text-primary)"
                      >
                        {pt.displayValue}
                      </text>
                    </g>
                  );
                })}
              </svg>
            </div>
          );
        })}

        <div className="vitals-date-axis" aria-label="Synchronized Dates">
          {points.map((pt) => (
            <span key={pt.date} className="tabular-nums">
              {pt.date}
            </span>
          ))}
        </div>
      </div>
    </div>
  );
}
