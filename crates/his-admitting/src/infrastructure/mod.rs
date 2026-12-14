//! PostgreSQL RLS and Envelope Encryption infrastructure contracts for `his-admitting`.

pub mod pg_repo;

use crate::domain::{
    AdmittingDomainError, Mrn, PatientAdmittingRepository, PatientChartSummary, TenantId,
};

/// Owned PostgreSQL schema for `his-admitting` tables.
pub const OWNED_SCHEMA: &str = "admitting";

/// Owned public-schema PostgreSQL tables for `his-admitting`.
pub const OWNED_TABLES: &[&str] = &[
    "patient_records",
    "encounters",
    "philhealth_memberships",
    "ecews_verifications",
];

/// Parameterized PostgreSQL statement that binds fail-closed tenant RLS inside a transaction.
pub const RLS_SET_TENANT_SQL: &str = "SELECT set_config('app.current_tenant_id', $1::text, true)";

/// Fail-closed tenant RLS execution context for PostgreSQL transactions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TenantRlsContext {
    tenant_id: TenantId,
}

impl TenantRlsContext {
    /// Creates an RLS transaction context bound to a verified tenant identifier.
    #[must_use]
    pub fn new(tenant_id: TenantId) -> Self {
        Self { tenant_id }
    }

    /// Returns the tenant UUID bound to `app.current_tenant_id`.
    #[must_use]
    pub fn tenant_id(&self) -> TenantId {
        self.tenant_id
    }
}

/// Envelope Encryption (KEK/DEK) contract for sensitive PHI fields stored at rest.
pub trait EnvelopeCipher: Send + Sync {
    /// Encrypts plaintext PHI using tenant-scoped Associated Authenticated Data (AAD).
    fn encrypt_phi(
        &self,
        tenant_id: TenantId,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, AdmittingDomainError>;

    /// Decrypts ciphertext PHI only when the tenant AAD matches the encrypting tenant.
    fn decrypt_phi(
        &self,
        tenant_id: TenantId,
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, AdmittingDomainError>;
}

/// Placeholder PostgreSQL repository skeleton pending Phase 2 admitting migrations.
#[derive(Debug, Default)]
pub struct PostgresPatientAdmittingRepository;

#[async_trait::async_trait]
impl PatientAdmittingRepository for PostgresPatientAdmittingRepository {
    async fn find_summary_by_mrn(
        &self,
        _tenant_id: TenantId,
        _mrn: &Mrn,
    ) -> Result<Option<PatientChartSummary>, AdmittingDomainError> {
        Err(AdmittingDomainError::PersistenceUnavailable)
    }
}
