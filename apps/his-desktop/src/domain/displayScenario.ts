import type { VitalDayPoint } from "../data/samplePatients";

export type DisplayScenario = "daylight" | "night" | "bedside";

export interface ScenarioSpec {
  id: DisplayScenario;
  label: string;
  shortLabel: string;
  minTouchTargetPx: number;
  usesRedBodyText: boolean;
  baseFontPx: number;
}

export const SCENARIO_METADATA: Record<DisplayScenario, ScenarioSpec> = {
  daylight: {
    id: "daylight",
    label: "Daylight Workstation",
    shortLabel: "Daylight",
    minTouchTargetPx: 36,
    usesRedBodyText: false,
    baseFontPx: 15,
  },
  night: {
    id: "night",
    label: "Night Shift (Low Glare)",
    shortLabel: "Night Shift",
    minTouchTargetPx: 38,
    usesRedBodyText: false,
    baseFontPx: 15,
  },
  bedside: {
    id: "bedside",
    label: "Bedside Large (Touch)",
    shortLabel: "Bedside",
    minTouchTargetPx: 44,
    usesRedBodyText: false,
    baseFontPx: 18,
  },
};

export type AlertTier = 1 | 2 | 3;

export function classifyAlertTier(flag: string): AlertTier {
  const upper = flag.trim().toUpperCase();
  if (
    upper.includes("PANIC") ||
    upper.includes("CRITICAL") ||
    upper.includes("BLOCKED") ||
    upper.includes("SEPSIS")
  ) {
    return 1;
  }
  if (
    upper.includes("HIGH") ||
    upper.includes("LOW") ||
    upper.includes("OVERDUE") ||
    upper.includes("ABNORMAL") ||
    upper.includes("DUE")
  ) {
    return 2;
  }
  return 3;
}

export function filterClinicalAlerts<T extends { flag: string; dedupeKey?: string }>(
  items: readonly T[],
  opts: { abnormalOnly: boolean; deduplicate: boolean },
): T[] {
  const seen = new Set<string>();
  const out: T[] = [];

  for (const item of items) {
    const tier = classifyAlertTier(item.flag);
    if (opts.abnormalOnly && tier === 3) {
      continue;
    }
    if (opts.deduplicate && item.dedupeKey) {
      if (seen.has(item.dedupeKey)) {
        continue;
      }
      seen.add(item.dedupeKey);
    }
    out.push(item);
  }
  return out;
}

export interface VitalTrackPoint {
  date: string;
  value: number;
  secondaryValue?: number;
  displayValue: string;
  shortValue?: string;
  outOfRange: boolean;
}

export interface VitalTrackSeries {
  id: "hr" | "bp" | "spo2" | "temp";
  label: string;
  unit: string;
  symbol: string;
  stroke: string;
  dashed?: string;
  domainMin: number;
  domainMax: number;
  normalRange: [number, number];
  points: VitalTrackPoint[];
}

export function buildVitalTracks(points: readonly VitalDayPoint[]): VitalTrackSeries[] {
  return [
    {
      id: "hr",
      label: "Heart Rate",
      unit: "bpm",
      symbol: "●",
      stroke: "#0369a1",
      domainMin: 45,
      domainMax: 150,
      normalRange: [60, 100],
      points: points.map((p) => ({
        date: p.date,
        value: p.hr,
        displayValue: `${p.hr}`,
        outOfRange: p.hr < 60 || p.hr > 100,
      })),
    },
    {
      id: "bp",
      label: "Blood Pressure (SBP/DBP)",
      unit: "mmHg",
      symbol: "■",
      stroke: "#0f4c81",
      dashed: "6 3",
      domainMin: 50,
      domainMax: 185,
      normalRange: [90, 140],
      points: points.map((p) => ({
        date: p.date,
        value: p.sbp,
        secondaryValue: p.dbp,
        displayValue: `${p.sbp}/${p.dbp}`,
        shortValue: `${p.sbp}/${p.dbp}`,
        outOfRange: p.sbp < 90 || p.sbp > 140,
      })),
    },
    {
      id: "spo2",
      label: "Oxygen Saturation (SpO2)",
      unit: "%",
      symbol: "▲",
      stroke: "#0f766e",
      dashed: "2 3",
      domainMin: 84,
      domainMax: 102,
      normalRange: [95, 100],
      points: points.map((p) => ({
        date: p.date,
        value: p.spo2,
        displayValue: `${p.spo2}% (${p.o2Note})`,
        shortValue: `${p.spo2}%`,
        outOfRange: p.spo2 < 95,
      })),
    },
    {
      id: "temp",
      label: "Temperature",
      unit: "°C",
      symbol: "◇",
      stroke: "#b45309",
      domainMin: 35.0,
      domainMax: 40.5,
      normalRange: [36.5, 37.5],
      points: points.map((p) => ({
        date: p.date,
        value: p.tempC,
        displayValue: `${p.tempC.toFixed(1)}°C`,
        outOfRange: p.tempC < 36.5 || p.tempC > 37.5,
      })),
    },
  ];
}
