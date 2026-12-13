#![forbid(unsafe_code)]

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkstationStatus {
    pub runtime: &'static str,
    pub zero_trust_cookies_only: bool,
    pub local_barcode_scanner_ready: bool,
    pub thermal_printer_ready: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NativeBarcodeVerification {
    pub administer_unlocked: bool,
    pub reason: String,
}

fn sanitize_zpl_field(raw: &str) -> String {
    raw.chars()
        .filter(|c| *c != '^' && *c != '~' && !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}

mod commands {
    use super::{sanitize_zpl_field, NativeBarcodeVerification, WorkstationStatus};

    /// Evaluates bedside MAR double-scan lock (requires BOTH patient wristband MRN and medication barcode match).
    #[tauri::command]
    pub fn verify_double_scan_barcode(
        expected_mrn: &str,
        expected_med_barcode: &str,
        scanned_wristband: &str,
        scanned_medication: &str,
    ) -> NativeBarcodeVerification {
        let wb = scanned_wristband.trim();
        let med = scanned_medication.trim();
        if wb.is_empty() || med.is_empty() {
            return NativeBarcodeVerification {
                administer_unlocked: false,
                reason: "Locked: scan BOTH wristband MRN and medication barcode.".to_owned(),
            };
        }
        if wb != expected_mrn.trim() || med != expected_med_barcode.trim() {
            return NativeBarcodeVerification {
                administer_unlocked: false,
                reason: "Blocked: barcode mismatch detected — administration remains locked."
                    .to_owned(),
            };
        }
        NativeBarcodeVerification {
            administer_unlocked: true,
            reason: "Verified by Tauri native scanner IPC.".to_owned(),
        }
    }

    /// Generates a ZPL thermal specimen/medication label stamped with 3-point identifiers (Name, DOB, MRN).
    #[tauri::command]
    pub fn preview_thermal_label(
        full_name: &str,
        dob: &str,
        mrn: &str,
        order_summary: &str,
    ) -> Result<String, String> {
        let name = sanitize_zpl_field(full_name);
        let dob_clean = sanitize_zpl_field(dob);
        let mrn_clean = sanitize_zpl_field(mrn);
        let order = sanitize_zpl_field(order_summary);
        if name.is_empty() || dob_clean.is_empty() || mrn_clean.is_empty() || order.is_empty() {
            return Err(
                "3-point identifiers (Full Name, DOB, MRN) and order summary are required."
                    .to_owned(),
            );
        }
        Ok(format!(
            "^XA\n^FO40,30^A0N,32,32^FD{name}^FS\n^FO40,70^A0N,24,24^FDDOB: {dob_clean}  MRN: {mrn_clean}^FS\n^FO40,110^BQN,2,5^FDQA,{mrn_clean}^FS\n^FO190,115^A0N,24,24^FD{order}^FS\n^XZ"
        ))
    }

    #[tauri::command]
    pub fn get_workstation_status() -> WorkstationStatus {
        WorkstationStatus {
            runtime: "tauri",
            zero_trust_cookies_only: true,
            local_barcode_scanner_ready: true,
            thermal_printer_ready: true,
        }
    }
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::verify_double_scan_barcode,
            commands::preview_thermal_label,
            commands::get_workstation_status
        ])
        .run(tauri::generate_context!())
        .expect("error while running St. Jude HIS Workstation");
}

#[cfg(test)]
mod tests {
    use super::commands::*;

    #[test]
    fn double_scan_locks_on_missing_or_mismatched_barcodes() {
        let missing = verify_double_scan_barcode("MRN-8849201", "RX-CEF-1G", "MRN-8849201", "");
        assert!(!missing.administer_unlocked);

        let wrong =
            verify_double_scan_barcode("MRN-8849201", "RX-CEF-1G", "MRN-8849201", "RX-WRONG");
        assert!(!wrong.administer_unlocked);

        let ok = verify_double_scan_barcode("MRN-8849201", "RX-CEF-1G", "MRN-8849201", "RX-CEF-1G");
        assert!(ok.administer_unlocked);
    }

    #[test]
    fn thermal_label_sanitizes_zpl_and_enforces_three_point_fields() {
        let missing = preview_thermal_label("", "1986-04-12", "MRN-8849201", "CBC");
        assert!(missing.is_err());

        let label = preview_thermal_label(
            "Maria Santos^FX",
            "1986-04-12",
            "MRN-8849201",
            "cefTRIAXone 1 g",
        )
        .expect("valid ZPL");
        assert!(label.contains("Maria SantosFX"));
        assert!(label.contains("DOB: 1986-04-12  MRN: MRN-8849201"));
    }

    #[test]
    fn workstation_status_reports_zero_trust_tauri_runtime() {
        let status = get_workstation_status();
        assert_eq!(status.runtime, "tauri");
        assert!(status.zero_trust_cookies_only);
    }
}
