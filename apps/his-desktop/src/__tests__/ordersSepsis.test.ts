import { describe, expect, test } from "vitest";
import {
  PRESET_ORDER_CATALOG,
  evaluateSepsisOpaLocal,
  nextSpecimenStage,
} from "../components/OrdersSepsisPanel";

describe("Orders Catalog, Lab Stepper & Sepsis OPA", () => {
  test("evaluateSepsisOpaLocal triggers Sepsis 3Hr Bundle when lactate >= 2.0 and SIRS >= 2", () => {
    const res = evaluateSepsisOpaLocal({
      lactateMmol: 2.8,
      tempC: 38.9,
      hrBpm: 114,
      sbpMmhg: 88,
      wbcCount: 16.2,
    });
    expect(res.triggered).toBe(true);
    expect(res.bundleName).toBe("SEPSIS_3HR_BUNDLE");
  });

  test("nextSpecimenStage advances strictly one step through the 5-stage Beaker Lab lifecycle", () => {
    expect(nextSpecimenStage("OrderPlaced")).toBe("SpecimenCollected");
    expect(nextSpecimenStage("SpecimenCollected")).toBe("StickerLabelPrinted");
    expect(nextSpecimenStage("StickerLabelPrinted")).toBe("LabProcessing");
    expect(nextSpecimenStage("LabProcessing")).toBe("Resulted");
    expect(nextSpecimenStage("Resulted")).toBe("Resulted");
    expect(PRESET_ORDER_CATALOG.some((o) => o.department === "Dietary")).toBe(true);
  });
});
