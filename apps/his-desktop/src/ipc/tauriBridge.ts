import { invoke } from "@tauri-apps/api/core";

export interface WorkstationStatus {
  runtime: "tauri" | "browser";
  zeroTrustCookiesOnly: boolean;
  localBarcodeScannerReady: boolean;
  thermalPrinterReady: boolean;
}

export interface NativeBarcodeVerification {
  administerUnlocked: boolean;
  reason: string;
}

function isTauriRuntime(): boolean {
  return (
    typeof window !== "undefined" &&
    Boolean((window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__)
  );
}

export async function fetchWorkstationStatus(): Promise<WorkstationStatus> {
  if (!isTauriRuntime()) {
    return {
      runtime: "browser",
      zeroTrustCookiesOnly: true,
      localBarcodeScannerReady: true,
      thermalPrinterReady: true,
    };
  }
  return invoke<WorkstationStatus>("get_workstation_status");
}

export async function verifyDoubleScanNative(args: {
  expectedMrn: string;
  expectedMedBarcode: string;
  scannedWristband: string;
  scannedMedication: string;
}): Promise<NativeBarcodeVerification> {
  if (!isTauriRuntime()) {
    const matched =
      args.scannedWristband.trim() === args.expectedMrn.trim() &&
      args.scannedMedication.trim() === args.expectedMedBarcode.trim();
    return {
      administerUnlocked: matched,
      reason: matched ? "Verified in browser fallback." : "Mismatch or incomplete scan.",
    };
  }
  return invoke<NativeBarcodeVerification>("verify_double_scan_barcode", args);
}

export async function renderThermalLabelPreview(args: {
  fullName: string;
  dob: string;
  mrn: string;
  orderSummary: string;
}): Promise<string> {
  if (!isTauriRuntime()) {
    return [
      "^XA",
      `^FO40,30^A0N,32,32^FD${args.fullName}^FS`,
      `^FO40,70^A0N,24,24^FDDOB: ${args.dob}  MRN: ${args.mrn}^FS`,
      `^FO40,110^BQN,2,5^FDQA,${args.mrn}^FS`,
      `^FO190,115^A0N,24,24^FD${args.orderSummary}^FS`,
      "^XZ",
    ].join("\n");
  }
  return invoke<string>("preview_thermal_label", args);
}
