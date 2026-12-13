//! PostgreSQL RLS and Envelope Encryption infrastructure contracts for `his-inventory`.

use crate::domain::{InventoryDomainError, InventoryItemId, InventoryRepository, TenantId};

/// Owned PostgreSQL schema for `his-inventory` tables.
pub const OWNED_SCHEMA: &str = "inventory";

/// Owned public-schema PostgreSQL tables for `his-inventory`.
pub const OWNED_TABLES: &[&str] = &["pharmacy_med_lots", "medical_devices"];

/// Parameterized PostgreSQL statement binding fail-closed tenant RLS.
pub const RLS_SET_TENANT_SQL: &str = "SELECT set_config('app.current_tenant_id', $1::text, true)";

/// Envelope Encryption (KEK/DEK) contract for controlled-substance audit payloads.
pub trait EnvelopeCipher: Send + Sync {
    fn encrypt_sensitive(
        &self,
        tenant_id: TenantId,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, InventoryDomainError>;

    fn decrypt_sensitive(
        &self,
        tenant_id: TenantId,
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, InventoryDomainError>;
}

/// Placeholder PostgreSQL repository skeleton pending Phase 2 inventory migrations.
#[derive(Debug, Default)]
pub struct PostgresInventoryRepository;

impl InventoryRepository for PostgresInventoryRepository {
    fn item_exists(
        &self,
        _tenant_id: TenantId,
        _item_id: InventoryItemId,
    ) -> Result<bool, InventoryDomainError> {
        Err(InventoryDomainError::PersistenceUnavailable)
    }
}
