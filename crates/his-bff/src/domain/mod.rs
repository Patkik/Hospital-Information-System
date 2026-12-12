//! Framework-agnostic BFF session, OpenFGA ReBAC, and capability-vector domain models.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Strongly-typed tenant boundary identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TenantId(Uuid);

impl TenantId {
    /// Parses a non-nil tenant UUID.
    pub fn parse(raw: &str) -> Result<Self, BffDomainError> {
        let parsed =
            Uuid::parse_str(raw.trim()).map_err(|_| BffDomainError::InvalidTenantContext)?;
        if parsed.is_nil() {
            return Err(BffDomainError::InvalidTenantContext);
        }
        Ok(Self(parsed))
    }
}

/// Capability vector attached by `his-bff` to every clinical API response.
/// Frontend UI renders controls purely from these server-computed flags—never local role checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CapabilityVector {
    pub can_view: bool,
    pub can_edit: bool,
    pub can_delete: bool,
    pub can_share: bool,
}

impl CapabilityVector {
    /// Fail-closed default when OpenFGA denies or authorization context is absent.
    #[must_use]
    pub const fn deny_all() -> Self {
        Self {
            can_view: false,
            can_edit: false,
            can_delete: false,
            can_share: false,
        }
    }
}

/// Standard BFF response envelope pairing payload data with OpenFGA capabilities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityEnvelope<T> {
    pub data: T,
    pub capabilities: CapabilityVector,
}

/// Zero-trust browser session cookie policy enforced by `his-bff`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionCookiePolicy {
    pub cookie_name: &'static str,
    pub http_only: bool,
    pub secure: bool,
    pub same_site: &'static str,
    pub exposes_raw_oauth_tokens: bool,
}

impl SessionCookiePolicy {
    /// Hardened default policy: encrypted `__Host-his_session`, `HttpOnly`, `Secure`, `SameSite=Lax`.
    #[must_use]
    pub const fn hardened() -> Self {
        Self {
            cookie_name: "__Host-his_session",
            http_only: true,
            secure: true,
            same_site: "Lax",
            exposes_raw_oauth_tokens: false,
        }
    }

    /// Verifies that the policy never weakens zero-trust browser isolation.
    pub fn validate(&self) -> Result<(), BffDomainError> {
        if !self.http_only || !self.secure || self.exposes_raw_oauth_tokens {
            return Err(BffDomainError::InsecureSessionPolicy);
        }
        Ok(())
    }
}

/// Resource target evaluated against OpenFGA schema 1.1 (`<resource_type>:<id>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthzObject {
    pub resource_type: String,
    pub resource_id: String,
}

impl AuthzObject {
    /// Validates OpenFGA object syntax against known clinical types.
    pub fn parse(resource_type: &str, resource_id: &str) -> Result<Self, BffDomainError> {
        const ALLOWED_TYPES: &[&str] = &["patient_chart", "order", "mar_entry", "ward", "shift"];
        if !ALLOWED_TYPES.contains(&resource_type) {
            return Err(BffDomainError::UnsupportedAuthzResourceType);
        }
        let id = resource_id.trim();
        if id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(BffDomainError::InvalidResourceId);
        }
        Ok(Self {
            resource_type: resource_type.to_owned(),
            resource_id: id.to_owned(),
        })
    }

    /// Formats the canonical OpenFGA object string (`type:id`).
    #[must_use]
    pub fn as_fga_object(&self) -> String {
        format!("{}:{}", self.resource_type, self.resource_id)
    }
}

/// Framework-agnostic OpenFGA ReBAC client contract.
pub trait AuthzClient: Send + Sync {
    /// Evaluates `(can_view, can_edit, can_delete, can_share)` for `subject` on `object`.
    fn evaluate_capabilities(
        &self,
        tenant_id: TenantId,
        subject_user_id: &str,
        object: &AuthzObject,
    ) -> Result<CapabilityVector, BffDomainError>;
}

/// Matchable domain errors for `his-bff`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum BffDomainError {
    #[error("missing or invalid tenant context")]
    InvalidTenantContext,
    #[error("unauthenticated session; valid encrypted BFF cookie required")]
    Unauthenticated,
    #[error("unsupported OpenFGA resource type")]
    UnsupportedAuthzResourceType,
    #[error("invalid resource identifier")]
    InvalidResourceId,
    #[error("session cookie policy violates zero-trust constraints")]
    InsecureSessionPolicy,
    #[error("OpenFGA authorization service unavailable")]
    AuthzUnavailable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_vector_defaults_fail_closed() {
        let caps = CapabilityVector::deny_all();
        assert!(!caps.can_view);
        assert!(!caps.can_edit);
        assert!(!caps.can_delete);
        assert!(!caps.can_share);
    }

    #[test]
    fn hardened_cookie_policy_rejects_non_httponly_or_token_exposure() {
        assert_eq!(SessionCookiePolicy::hardened().validate(), Ok(()));
        let broken = SessionCookiePolicy {
            exposes_raw_oauth_tokens: true,
            ..SessionCookiePolicy::hardened()
        };
        assert_eq!(
            broken.validate(),
            Err(BffDomainError::InsecureSessionPolicy)
        );
    }
}
