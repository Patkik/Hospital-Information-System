import { describe, expect, test } from "vitest";
import { buildBrainHourBuckets } from "../components/TheBrainTimeline";
import { toggleSpotlightMetric } from "../components/SynopsisSpotlight";

describe("Epic The Brain & Synopsis/Spotlight", () => {
  test("buildBrainHourBuckets renders 12 hourly columns for 12h shift and flags overdue tasks", () => {
    const buckets = buildBrainHourBuckets(7, 12, [
      { id: "t1", hour: 8, category: "MED", label: "cefTRIAXone 1g IV", status: "OVERDUE" },
    ]);
    expect(buckets).toHaveLength(12);
    expect(buckets[1].hourLabel).toBe("08:00");
    expect(buckets[1].tasks[0].status).toBe("OVERDUE");
  });

  test("toggleSpotlightMetric pins critical lab values up to cap of 4 and unpins on second click", () => {
    let pins: string[] = [];
    for (const id of ["creat", "wbc", "lactate", "k", "hgb"]) {
      pins = toggleSpotlightMetric(pins, id, 4);
    }
    expect(pins).toEqual(["creat", "wbc", "lactate", "k"]);
    expect(toggleSpotlightMetric(pins, "wbc", 4)).toEqual(["creat", "lactate", "k"]);
  });
});
