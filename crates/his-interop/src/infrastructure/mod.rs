//! PostgreSQL RLS and Envelope Encryption infrastructure contracts for `his-interop`.

use crate::domain::{InteropDomainError, InteropEndpointRepository, TenantId};

/// Owned PostgreSQL schema for `his-interop` tables (SMART clients, HL7 queues, FHIRcast).
pub const OWNED_SCHEMA: &str = "interop";

/// Owned public-schema PostgreSQL tables for `his-interop`.
pub const OWNED_TABLES: &[&str] = &[
    "philhealth_yakap_encounters",
    "epic_connections",
    "oauth_connections",
    "refresh_tokens",
    "smart_jti_replay",
];

/// Parameterized PostgreSQL statement binding fail-closed tenant RLS.
pub const RLS_SET_TENANT_SQL: &str = "SELECT set_config('app.current_tenant_id', $1::text, true)";

/// Envelope Encryption (KEK/DEK) contract for persisted HL7 v2 / FHIR exchange payloads.
pub trait EnvelopeCipher: Send + Sync {
    fn encrypt_phi(
        &self,
        tenant_id: TenantId,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, InteropDomainError>;

    fn decrypt_phi(
        &self,
        tenant_id: TenantId,
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, InteropDomainError>;
}

/// Placeholder PostgreSQL repository skeleton pending Phase 2 interop migrations.
#[derive(Debug, Default)]
pub struct PostgresInteropRepository;

impl InteropEndpointRepository for PostgresInteropRepository {
    fn client_registered(
        &self,
        _tenant_id: TenantId,
        _client_id: &str,
    ) -> Result<bool, InteropDomainError> {
        Err(InteropDomainError::PersistenceUnavailable)
    }
}
