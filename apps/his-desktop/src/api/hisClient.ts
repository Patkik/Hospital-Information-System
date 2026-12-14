import {
  bffFetchJson,
  type CapabilityVector,
} from "../domain/clinicalSafety";

export interface CapabilityEnvelope<T> {
  data: T;
  capabilities: CapabilityVector;
}

export interface ShiftLifecyclePayload {
  shift_id: string;
  active: boolean;
  consistency: string;
}

export interface WardRosterPayload {
  ward_id: string;
  scope: string;
  status: string;
}

export interface HisClient {
  baseUrl: string;
  tenantId: string;
  fetchCapabilities(
    resourceType: string,
    id: string,
    consistency?: "minimize" | "higher",
  ): Promise<CapabilityEnvelope<{ object: string; tenant_id: string }>>;
  signInWardShift(
    shiftId: string,
    durationHours: 8 | 12,
  ): Promise<CapabilityEnvelope<ShiftLifecyclePayload>>;
  signOutWardShift(shiftId: string): Promise<CapabilityEnvelope<ShiftLifecyclePayload>>;
  fetchWardRoster(wardId: string): Promise<CapabilityEnvelope<WardRosterPayload>>;
}

export function createHisClient(baseUrl: string, tenantId: string): HisClient {
  const cleanBase = baseUrl.replace(/\/+$/, "");
  return {
    baseUrl: cleanBase,
    tenantId,
    fetchCapabilities(resourceType, id, consistency = "higher") {
      return bffFetchJson(
        cleanBase,
        `/api/v1/capabilities/${encodeURIComponent(resourceType)}/${encodeURIComponent(id)}`,
        {
          method: "GET",
          tenantId,
          extraHeaders: consistency === "higher" ? { "x-his-consistency": "higher" } : undefined,
        },
      );
    },
    signInWardShift(shiftId, durationHours) {
      return bffFetchJson(cleanBase, "/api/v1/shifts/sign-in", {
        method: "POST",
        tenantId,
        body: { shift_id: shiftId, duration_hours: durationHours },
      });
    },
    signOutWardShift(shiftId) {
      return bffFetchJson(cleanBase, "/api/v1/shifts/sign-out", {
        method: "POST",
        tenantId,
        body: { shift_id: shiftId },
      });
    },
    fetchWardRoster(wardId) {
      return bffFetchJson(
        cleanBase,
        `/api/v1/charting/wards/${encodeURIComponent(wardId)}`,
        { method: "GET", tenantId },
      );
    },
  };
}
