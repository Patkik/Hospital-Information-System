//! PostgreSQL RLS and Envelope Encryption infrastructure contracts for `his-billing`.

pub mod pg_repo;

use crate::domain::{BillingAccountId, BillingAccountRepository, BillingDomainError, TenantId};

/// Owned PostgreSQL schema for `his-billing` tables.
pub const OWNED_SCHEMA: &str = "billing";

/// Owned public-schema PostgreSQL tables for `his-billing`.
pub const OWNED_TABLES: &[&str] = &[
    "billing_accounts",
    "philhealth_acr_rates",
    "philhealth_claims",
    "philhealth_eccsa_uploads",
];

/// Parameterized PostgreSQL statement binding fail-closed tenant RLS.
pub const RLS_SET_TENANT_SQL: &str = "SELECT set_config('app.current_tenant_id', $1::text, true)";

/// Envelope Encryption (KEK/DEK) contract for payer subscriber/guarantor identifiers.
pub trait EnvelopeCipher: Send + Sync {
    fn encrypt_phi(
        &self,
        tenant_id: TenantId,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, BillingDomainError>;

    fn decrypt_phi(
        &self,
        tenant_id: TenantId,
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, BillingDomainError>;
}

/// Placeholder PostgreSQL repository skeleton pending Phase 2 billing migrations.
#[derive(Debug, Default)]
pub struct PostgresBillingAccountRepository;

#[async_trait::async_trait]
impl BillingAccountRepository for PostgresBillingAccountRepository {
    async fn account_exists(
        &self,
        _tenant_id: TenantId,
        _account_id: BillingAccountId,
    ) -> Result<bool, BillingDomainError> {
        Err(BillingDomainError::PersistenceUnavailable)
    }
}
