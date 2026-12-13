//! Framework-agnostic cryptographic, PhilHealth, domain event, and SMART client assertion contracts.

pub mod events;
pub mod philhealth;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Error, Debug)]
pub enum CryptoError {
    #[error("KMS key revoked or unavailable for tenant {tenant_id} (crypto-shredded)")]
    KekUnavailable { tenant_id: Uuid },

    #[error("KMS wrap/unwrap failed: {0}")]
    KmsFailure(String),

    #[error("AEAD encryption/decryption failed")]
    AeadFailure,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedPayload {
    pub ciphertext: Vec<u8>,
    pub wrapped_dek: Vec<u8>,
    pub nonce: [u8; 12],
    pub kek_version: String,
}

#[async_trait]
pub trait KmsProvider: Send + Sync {
    /// Wraps a plaintext 32-byte DEK using the tenant's KMS KEK (AWS KMS, GCP KMS, Azure Key Vault, or Vault Transit).
    async fn wrap_dek(
        &self,
        tenant_id: Uuid,
        dek_plaintext: &[u8; 32],
    ) -> Result<(Vec<u8>, String), CryptoError>;

    /// Unwraps a stored wrapped_dek using the tenant's KMS KEK. Fails closed if KEK is revoked.
    async fn unwrap_dek(
        &self,
        tenant_id: Uuid,
        wrapped_dek: &[u8],
        kek_version: &str,
    ) -> Result<Zeroizing<[u8; 32]>, CryptoError>;
}

/// SMART Backend Services RS384 private_key_jwt claims (RFC 7523 / SMART v2.2.0).
#[derive(Debug, Serialize)]
pub struct SmartClientAssertionClaims {
    pub iss: String, // client_id
    pub sub: String, // client_id
    pub aud: String, // discovered token_endpoint
    pub jti: String, // unique single-use UUID
    pub iat: i64,
    pub nbf: i64,
    pub exp: i64, // <= iat + 300s
}
