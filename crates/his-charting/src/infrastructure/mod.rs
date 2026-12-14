//! PostgreSQL RLS and Envelope Encryption infrastructure contracts for `his-charting`.

pub mod pg_repo;

use crate::domain::{ChartingDomainError, ShiftWindow, TenantId, WardId, WardShiftRepository};

/// Owned PostgreSQL schema for `his-charting` tables.
pub const OWNED_SCHEMA: &str = "charting";

/// Owned public-schema PostgreSQL tables for `his-charting`.
pub const OWNED_TABLES: &[&str] = &[
    "wards",
    "shift_assignments",
    "flowsheet_entries",
    "clinical_notes",
];

/// Parameterized PostgreSQL statement binding fail-closed tenant RLS.
pub const RLS_SET_TENANT_SQL: &str = "SELECT set_config('app.current_tenant_id', $1::text, true)";

/// Envelope Encryption (KEK/DEK) contract for clinical note and flowsheet PHI.
pub trait EnvelopeCipher: Send + Sync {
    fn encrypt_phi(
        &self,
        tenant_id: TenantId,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, ChartingDomainError>;

    fn decrypt_phi(
        &self,
        tenant_id: TenantId,
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, ChartingDomainError>;
}

/// Placeholder PostgreSQL repository skeleton pending Phase 2 charting migrations.
#[derive(Debug, Default)]
pub struct PostgresWardShiftRepository;

#[async_trait::async_trait]
impl WardShiftRepository for PostgresWardShiftRepository {
    async fn find_active_shift(
        &self,
        _tenant_id: TenantId,
        _ward_id: &WardId,
    ) -> Result<Option<ShiftWindow>, ChartingDomainError> {
        Err(ChartingDomainError::PersistenceUnavailable)
    }
}
