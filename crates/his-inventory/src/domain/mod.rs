//! Framework-agnostic domain models, repository traits, and errors for `his-inventory`.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Strongly-typed tenant boundary identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TenantId(Uuid);

impl TenantId {
    /// Parses a non-nil tenant UUID.
    pub fn parse(raw: &str) -> Result<Self, InventoryDomainError> {
        let parsed =
            Uuid::parse_str(raw.trim()).map_err(|_| InventoryDomainError::InvalidTenantContext)?;
        if parsed.is_nil() {
            return Err(InventoryDomainError::InvalidTenantContext);
        }
        Ok(Self(parsed))
    }
}

/// Inventory item identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InventoryItemId(Uuid);

impl InventoryItemId {
    /// Parses a non-nil inventory item UUID.
    pub fn parse(raw: &str) -> Result<Self, InventoryDomainError> {
        let parsed =
            Uuid::parse_str(raw.trim()).map_err(|_| InventoryDomainError::InvalidItemId)?;
        if parsed.is_nil() {
            return Err(InventoryDomainError::InvalidItemId);
        }
        Ok(Self(parsed))
    }
}

/// Segregated operational alert target team (zero cross-team alert noise).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AlertAudience {
    PharmacyOnly,
    MaintenanceOnly,
}

/// Strict domain segregation between Pharmacy stock and Medical Devices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "partition", rename_all = "snake_case")]
pub enum StockPartition {
    Pharmacy {
        ndc_code: String,
        lot_number: String,
        expires_on: NaiveDate,
    },
    MedicalDevice {
        asset_tag: String,
        chip_serial: String,
        next_maintenance_on: NaiveDate,
    },
}

impl StockPartition {
    /// Returns the strictly segregated operational audience for alerts on this asset.
    #[must_use]
    pub const fn alert_audience(&self) -> AlertAudience {
        match self {
            Self::Pharmacy { .. } => AlertAudience::PharmacyOnly,
            Self::MedicalDevice { .. } => AlertAudience::MaintenanceOnly,
        }
    }

    /// Returns `true` when pharmacy stock is expired or within `alert_days` of expiry.
    #[must_use]
    pub fn requires_expiration_alert(&self, today: NaiveDate, alert_days: i64) -> bool {
        match self {
            Self::Pharmacy { expires_on, .. } => {
                (*expires_on - today).num_days() <= alert_days.max(0)
            }
            Self::MedicalDevice { .. } => false,
        }
    }

    /// Returns `true` when a medical device is due or overdue for QR/chip maintenance.
    #[must_use]
    pub fn requires_maintenance(&self, today: NaiveDate) -> bool {
        match self {
            Self::MedicalDevice {
                next_maintenance_on,
                ..
            } => *next_maintenance_on <= today,
            Self::Pharmacy { .. } => false,
        }
    }
}

/// Single-pass QR/RFID room scan batch for medical device inventory audits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomScanBatch {
    pub room_id: String,
    pub scanned_asset_tags: Vec<String>,
}

impl RoomScanBatch {
    /// Validates room identifier and deduplicates scanned QR/chip tags deterministically.
    pub fn deduplicated(room_id: &str, raw_tags: &[&str]) -> Result<Self, InventoryDomainError> {
        let room = room_id.trim();
        if room.is_empty() {
            return Err(InventoryDomainError::InvalidRoomScan);
        }
        let mut unique = BTreeSet::new();
        for tag in raw_tags {
            let trimmed = tag.trim();
            if !trimmed.is_empty() {
                unique.insert(trimmed.to_owned());
            }
        }
        if unique.is_empty() {
            return Err(InventoryDomainError::InvalidRoomScan);
        }
        Ok(Self {
            room_id: room.to_owned(),
            scanned_asset_tags: unique.into_iter().collect(),
        })
    }
}

/// Framework-agnostic repository contract for segregated inventory records.
pub trait InventoryRepository: Send + Sync {
    /// Checks whether an item exists strictly inside the caller's tenant boundary.
    fn item_exists(
        &self,
        tenant_id: TenantId,
        item_id: InventoryItemId,
    ) -> Result<bool, InventoryDomainError>;
}

/// Matchable domain errors for `his-inventory`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum InventoryDomainError {
    #[error("missing or invalid tenant context")]
    InvalidTenantContext,
    #[error("invalid inventory item identifier")]
    InvalidItemId,
    #[error("invalid room scan batch; room ID and at least one tag required")]
    InvalidRoomScan,
    #[error("cross-partition stock operation is forbidden")]
    PartitionViolation,
    #[error("inventory persistence unavailable")]
    PersistenceUnavailable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pharmacy_expiration_and_device_maintenance_stay_segregated() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).expect("date");
        let med = StockPartition::Pharmacy {
            ndc_code: "00069-0151-01".to_owned(),
            lot_number: "LOT-44".to_owned(),
            expires_on: NaiveDate::from_ymd_opt(2026, 6, 20).expect("date"),
        };
        let pump = StockPartition::MedicalDevice {
            asset_tag: "QR-INF-09".to_owned(),
            chip_serial: "NFC-8831".to_owned(),
            next_maintenance_on: NaiveDate::from_ymd_opt(2026, 5, 30).expect("date"),
        };

        assert_eq!(med.alert_audience(), AlertAudience::PharmacyOnly);
        assert_eq!(pump.alert_audience(), AlertAudience::MaintenanceOnly);
        assert!(med.requires_expiration_alert(today, 30));
        assert!(!med.requires_maintenance(today));
        assert!(pump.requires_maintenance(today));
        assert!(!pump.requires_expiration_alert(today, 30));
    }

    #[test]
    fn room_scan_batch_deduplicates_tags_and_rejects_empty() {
        let batch =
            RoomScanBatch::deduplicated("ICU-104B", &["QR-1", "QR-2", "QR-1"]).expect("valid scan");
        assert_eq!(batch.scanned_asset_tags, vec!["QR-1", "QR-2"]);
        assert_eq!(
            RoomScanBatch::deduplicated("", &["QR-1"]),
            Err(InventoryDomainError::InvalidRoomScan)
        );
    }
}
