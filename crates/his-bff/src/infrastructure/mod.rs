//! OpenFGA ReBAC client adapter, encrypted session store, and RLS context for `his-bff`.

use serde::Serialize;

use crate::domain::{
    AuthzCheckOptions, AuthzClient, AuthzObject, BffDomainError, CapabilityVector, ContextualTuple,
    TenantId,
};

/// Parameterized PostgreSQL statement binding fail-closed tenant RLS.
pub const RLS_SET_TENANT_SQL: &str = "SELECT set_config('app.current_tenant_id', $1::text, true)";

/// OpenFGA HTTP/gRPC connection configuration (never embeds secrets in code).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenFgaConfig {
    pub api_url: String,
    pub store_id: String,
    pub authorization_model_id: Option<String>,
}

/// Wire payload builder for OpenFGA `/stores/{store_id}/check` requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpenFgaCheckRequest {
    pub user: String,
    pub relation: String,
    pub object: String,
    pub consistency: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub contextual_tuples: Vec<ContextualTuple>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_time: Option<String>,
}

impl OpenFgaCheckRequest {
    /// Builds a typed OpenFGA Check request carrying explicit consistency and audited contextual tuples.
    #[must_use]
    pub fn new(
        subject_user_id: &str,
        relation: &str,
        object: &AuthzObject,
        options: AuthzCheckOptions,
    ) -> Self {
        // authz:contextual-tuples ephemeral shift/float override forwarded from verified his-bff session
        let contextual_tuples = options.contextual_tuples;
        Self {
            user: subject_user_id.to_owned(),
            relation: relation.to_owned(),
            object: object.as_fga_object(),
            consistency: options.consistency.as_wire_str(),
            contextual_tuples,
            current_time: options.current_time_rfc3339,
        }
    }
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
