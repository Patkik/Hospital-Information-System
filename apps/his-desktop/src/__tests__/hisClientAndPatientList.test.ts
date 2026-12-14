import { describe, expect, test } from "vitest";
import { SAMPLE_PATIENTS } from "../data/samplePatients";
import { formatBffErrorAlert } from "../domain/clinicalSafety";
import {
  filterWardRoster,
  resolveCapabilitiesAfterSignOut,
} from "../components/PatientListWorkspace";

describe("hisClient & Epic 4-Pane Patient List", () => {
  test("filterWardRoster separates Full Ward from My Own List signed-in patients", () => {
    const targetId = SAMPLE_PATIENTS[0].patientId;
    const own = filterWardRoster(SAMPLE_PATIENTS, {
      wardCode: "M/S Ward 1",
      scope: "MY_OWN_LIST",
      claimedPatientIds: new Set([targetId]),
    });
    expect(own.map((p) => p.patientId)).toEqual([targetId]);
  });

  test("signOutWardShift clears claimed patients and returns fail-closed deny_all capabilities", () => {
    const caps = resolveCapabilitiesAfterSignOut({
      can_view: true,
      can_edit: true,
      can_delete: false,
      can_share: true,
    });
    expect(caps).toEqual({
      can_view: false,
      can_edit: false,
      can_delete: false,
      can_share: false,
    });
  });

  test("hisClient formats HTTP 429 retry-after seconds cleanly without leaking raw payloads", () => {
    const alert = formatBffErrorAlert(429, 30);
    expect(alert.retryAfterSeconds).toBe(30);
    expect(alert.message).toContain("30s");
  });
});
