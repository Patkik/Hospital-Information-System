//! PostgreSQL RLS and Envelope Encryption infrastructure contracts for `his-orders-mar`.

pub mod pg_repo;

use crate::domain::{OrderId, OrdersMarDomainError, OrdersMarRepository, TenantId};

/// Owned PostgreSQL schema for `his-orders-mar` tables.
pub const OWNED_SCHEMA: &str = "orders_mar";

/// Owned public-schema PostgreSQL tables for `his-orders-mar`.
pub const OWNED_TABLES: &[&str] = &[
    "clinical_orders",
    "specimen_tracking",
    "mar_administrations",
];

/// Parameterized PostgreSQL statement binding fail-closed tenant RLS.
pub const RLS_SET_TENANT_SQL: &str = "SELECT set_config('app.current_tenant_id', $1::text, true)";

/// Envelope Encryption (KEK/DEK) contract for MAR notes and barcode audit payloads.
pub trait EnvelopeCipher: Send + Sync {
    fn encrypt_phi(
        &self,
        tenant_id: TenantId,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, OrdersMarDomainError>;

    fn decrypt_phi(
        &self,
        tenant_id: TenantId,
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, OrdersMarDomainError>;
}

/// Placeholder PostgreSQL repository skeleton pending Phase 2 orders/MAR migrations.
#[derive(Debug, Default)]
pub struct PostgresOrdersMarRepository;

#[async_trait::async_trait]
impl OrdersMarRepository for PostgresOrdersMarRepository {
    async fn order_exists(
        &self,
        _tenant_id: TenantId,
        _order_id: OrderId,
    ) -> Result<bool, OrdersMarDomainError> {
        Err(OrdersMarDomainError::PersistenceUnavailable)
    }
}
