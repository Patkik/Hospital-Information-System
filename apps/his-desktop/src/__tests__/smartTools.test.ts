import { describe, expect, test } from "vitest";
import {
  canSignClinicalNote,
  expandSmartTools,
  findWildcardSpans,
} from "../domain/smartTools";

describe("Epic SmartTools Engine & *** Wildcard Sign Hard-Stop", () => {
  test("expandSmartTools resolves @NAME@, @MRN@, @ALLERGIES@ and .dot SmartPhrases", () => {
    const out = expandSmartTools("Pt @NAME@ (@MRN@) allergies: @ALLERGIES@ .cap_progress", {
      fullName: "Maria Elena Santos",
      ageYears: 40,
      mrn: "MRN-8849201",
      latestVitals: "HR 82 BP 128/76 SpO2 98%",
      allergies: ["Penicillin (Anaphylaxis)"],
    });
    expect(out).toContain("Maria Elena Santos (MRN-8849201)");
    expect(out).toContain("Penicillin (Anaphylaxis)");
    expect(out).toContain("cefTRIAXone");
  });

  test("canSignClinicalNote blocks legal signing when unresolved *** wildcards remain", () => {
    const blocked = canSignClinicalNote("Assessment: CAP improving. Plan: follow up in *** days.");
    expect(blocked.allowed).toBe(false);
    expect(blocked.unresolvedWildcards).toBe(1);
    expect(findWildcardSpans("A *** B ***")).toEqual([
      { start: 2, end: 5 },
      { start: 8, end: 11 },
    ]);

    const ok = canSignClinicalNote("Assessment: CAP improving. Plan: follow up in 3 days.");
    expect(ok.allowed).toBe(true);
    expect(ok.unresolvedWildcards).toBe(0);
  });
});
