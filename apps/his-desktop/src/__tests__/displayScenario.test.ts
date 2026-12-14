import { describe, expect, test } from "vitest";
import {
  SCENARIO_METADATA,
  buildVitalTracks,
  classifyAlertTier,
  filterClinicalAlerts,
} from "../domain/displayScenario";

describe("Evidence-Based Clinical Readability System", () => {
  test("night scenario forbids red body text and bedside enforces >= 44px touch targets", () => {
    expect(SCENARIO_METADATA.night.usesRedBodyText).toBe(false);
    expect(SCENARIO_METADATA.bedside.minTouchTargetPx).toBeGreaterThanOrEqual(44);
    expect(SCENARIO_METADATA.bedside.baseFontPx).toBeGreaterThanOrEqual(18);
    expect(SCENARIO_METADATA.daylight.minTouchTargetPx).toBeGreaterThanOrEqual(36);
  });

  test("filterClinicalAlerts hides Tier 3 NORMAL entries and deduplicates repeated within-patient alerts", () => {
    expect(classifyAlertTier("PANIC")).toBe(1);
    expect(classifyAlertTier("HIGH")).toBe(2);
    expect(classifyAlertTier("NORMAL")).toBe(3);

    const input = [
      { flag: "NORMAL", dedupeKey: "k-norm", label: "Na 139" },
      { flag: "HIGH", dedupeKey: "wbc", label: "WBC 15.8" },
      { flag: "HIGH", dedupeKey: "wbc", label: "WBC 15.8 (repeat)" },
      { flag: "PANIC", dedupeKey: "lactate", label: "Lactate 4.2" },
    ];
    const filtered = filterClinicalAlerts(input, { abnormalOnly: true, deduplicate: true });
    expect(filtered.map((x) => x.label)).toEqual(["WBC 15.8", "Lactate 4.2"]);
  });

  test("buildVitalTracks produces 4 non-overlapping sparkline tracks with normal reference bands", () => {
    const tracks = buildVitalTracks([
      { date: "12/03", hr: 95, sbp: 140, dbp: 88, tempC: 38.2, spo2: 91, o2Note: "RA" },
      { date: "12/04", hr: 82, sbp: 128, dbp: 76, tempC: 36.9, spo2: 98, o2Note: "RA" },
    ]);
    expect(tracks.map((t) => t.id)).toEqual(["hr", "bp", "spo2", "temp"]);
    expect(tracks.find((t) => t.id === "spo2")?.normalRange).toEqual([95, 100]);
    expect(tracks.find((t) => t.id === "hr")?.normalRange).toEqual([60, 100]);
    expect(tracks.find((t) => t.id === "temp")?.normalRange).toEqual([36.5, 37.5]);
  });
});
