import type { VitalDayPoint } from "../data/samplePatients";

export function VitalsChart({ points }: { points: VitalDayPoint[] }) {
  const width = 560;
  const height = 190;
  const padX = 48;
  const padTop = 22;
  const padBottom = 34;
  const plotW = width - padX * 2;
  const plotH = height - padTop - padBottom;

  const yMin = 60;
  const yMax = 165;
  const xFor = (idx: number) =>
    points.length <= 1 ? padX + plotW / 2 : padX + (idx / (points.length - 1)) * plotW;
  const yFor = (val: number) =>
    padTop + plotH - ((Math.min(yMax, Math.max(yMin, val)) - yMin) / (yMax - yMin)) * plotH;

  const hrPath = points
    .map((p, i) => `${i === 0 ? "M" : "L"} ${xFor(i).toFixed(1)} ${yFor(p.hr).toFixed(1)}`)
    .join(" ");
  const sbpPath = points
    .map((p, i) => `${i === 0 ? "M" : "L"} ${xFor(i).toFixed(1)} ${yFor(p.sbp).toFixed(1)}`)
    .join(" ");
  const spo2Path = points
    .map((p, i) => `${i === 0 ? "M" : "L"} ${xFor(i).toFixed(1)} ${yFor(p.spo2).toFixed(1)}`)
    .join(" ");

  return (
    <div className="vitals-chart-wrap">
      <div className="vitals-legend" aria-label="Color-blind-safe Vitals Legend">
        <span>● HR (bpm)</span>
        <span>■ SBP (mmHg, dashed)</span>
        <span>▲ SpO2 (%, dotted)</span>
        <span>◇ Temp (°C)</span>
      </div>
      <svg
        viewBox={`0 0 ${width} ${height}`}
        className="vitals-svg"
        role="img"
        aria-label="7-Day Graphic Vitals Trend"
      >
        {[80, 100, 120, 140, 160].map((tick) => {
          const y = yFor(tick);
          return (
            <g key={tick}>
              <line x1={padX} y1={y} x2={width - padX} y2={y} stroke="#e2e8f0" strokeWidth="1" />
              <text x={padX - 8} y={y + 4} textAnchor="end" fontSize="10" fill="#475569">
                {tick}
              </text>
            </g>
          );
        })}

        <path d={sbpPath} fill="none" stroke="#0f4c81" strokeWidth="2.2" strokeDasharray="6 3" />
        <path d={hrPath} fill="none" stroke="#b91c1c" strokeWidth="2.2" />
        <path d={spo2Path} fill="none" stroke="#0f766e" strokeWidth="2.2" strokeDasharray="2 3" />

        {points.map((p, i) => {
          const x = xFor(i);
          const yHr = yFor(p.hr);
          const ySbp = yFor(p.sbp);
          const ySpo2 = yFor(p.spo2);
          return (
            <g key={p.date}>
              <circle cx={x} cy={yHr} r="3.5" fill="#b91c1c" />
              <text x={x} y={yHr - 7} textAnchor="middle" fontSize="10" fill="#991b1b">
                {p.hr}
              </text>

              <rect x={x - 3.5} y={ySbp - 3.5} width="7" height="7" fill="#0f4c81" />
              <text x={x} y={ySbp - 8} textAnchor="middle" fontSize="10" fill="#0f4c81">
                {p.sbp}/{p.dbp}
              </text>

              <polygon
                points={`${x},${ySpo2 - 4} ${x - 4},${ySpo2 + 3} ${x + 4},${ySpo2 + 3}`}
                fill="#0f766e"
              />
              <text x={x} y={ySpo2 + 13} textAnchor="middle" fontSize="10" fill="#0f766e">
                {p.spo2}%
              </text>

              <text x={x} y={height - 14} textAnchor="middle" fontSize="10" fill="#334155">
                {p.date} • {p.tempC.toFixed(1)}°C ({p.o2Note})
              </text>
            </g>
          );
        })}
      </svg>
    </div>
  );
}
