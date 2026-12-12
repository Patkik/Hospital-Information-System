//! OpenFGA ReBAC client adapter, encrypted session store, and RLS context for `his-bff`.

use crate::domain::{AuthzClient, AuthzObject, BffDomainError, CapabilityVector, TenantId};

/// Owned PostgreSQL schema for `his-bff` session and WebAuthn passkey credentials.
pub const OWNED_SCHEMA: &str = "bff_auth";

/// Parameterized PostgreSQL statement binding fail-closed tenant RLS.
pub const RLS_SET_TENANT_SQL: &str = "SELECT set_config('app.current_tenant_id', $1::text, true)";

/// OpenFGA HTTP/gRPC connection configuration (never embeds secrets in code).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenFgaConfig {
    pub api_url: String,
    pub store_id: String,
    pub authorization_model_id: Option<String>,
}

/// Envelope Encryption (KEK/DEK) contract for encrypted `HttpOnly` BFF sessions and OAuth tokens.
pub trait EnvelopeSessionCipher: Send + Sync {
    fn encrypt_session(
        &self,
        tenant_id: TenantId,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, BffDomainError>;

    fn decrypt_session(
        &self,
        tenant_id: TenantId,
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, BffDomainError>;
}

/// Fail-closed OpenFGA client adapter used until live OpenFGA store wiring is configured.
/// Never falls back to hardcoded role checks; always denies all capabilities.
#[derive(Debug, Default)]
pub struct FailClosedOpenFgaClient;

impl AuthzClient for FailClosedOpenFgaClient {
    fn evaluate_capabilities(
        &self,
        _tenant_id: TenantId,
        _subject_user_id: &str,
        _object: &AuthzObject,
    ) -> Result<CapabilityVector, BffDomainError> {
        Ok(CapabilityVector::deny_all())
    }
}
