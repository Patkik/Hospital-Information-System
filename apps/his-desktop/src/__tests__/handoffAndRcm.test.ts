import { describe, expect, test } from "vitest";
import {
  buildAvsSummaryText,
  canFinalizeMedRec,
  validatePointerLink,
} from "../components/HandoffRcmPanel";

describe("Handoff, Discharge MedRec, AVS & RCM Diagnosis Pointer Linking", () => {
  test("canFinalizeMedRec blocks pending home medications and allows resolved items", () => {
    expect(
      canFinalizeMedRec([
        { id: "m1", name: "Metformin 500 mg PO", origin: "HOME", disposition: "PENDING" },
      ]).allowed,
    ).toBe(false);

    expect(
      canFinalizeMedRec([
        { id: "m1", name: "Metformin 500 mg PO", origin: "HOME", disposition: "CONTINUE" },
        { id: "m2", name: "cefTRIAXone 1 g IV", origin: "INPATIENT", disposition: "AUTO_DC" },
      ]).allowed,
    ).toBe(true);
  });

  test("validatePointerLink requires >= 1 ICD-10 code and optional 2-char CPT modifier", () => {
    expect(validatePointerLink("99223", "259", ["J15.9"]).valid).toBe(false);
    expect(validatePointerLink("99223", "25", []).valid).toBe(false);
    expect(validatePointerLink("99223", "25", ["J15.9"]).valid).toBe(true);

    const avs = buildAvsSummaryText("Maria Santos", "MRN-8849201", [
      { id: "m1", name: "Metformin 500 mg PO", origin: "HOME", disposition: "CONTINUE" },
    ]);
    expect(avs).toContain("Maria Santos");
    expect(avs).toContain("CONTINUE: Metformin 500 mg PO");
  });
});
