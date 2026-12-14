//! Framework-agnostic BFF session, PKCE S256, WebAuthn Passkey, and OpenFGA ReBAC domain models.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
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

impl std::fmt::Display for TenantId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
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
    /// Hardened default policy: encrypted `__Host-his_sid`, `HttpOnly`, `Secure`, `SameSite=Strict`.
    #[must_use]
    pub const fn hardened() -> Self {
        Self {
            cookie_name: "__Host-his_sid",
            http_only: true,
            secure: true,
            same_site: "Strict",
            exposes_raw_oauth_tokens: false,
        }
    }

    /// Verifies that the policy never weakens zero-trust browser isolation.
    pub fn validate(&self) -> Result<(), BffDomainError> {
        if !self.http_only
            || !self.secure
            || self.same_site != "Strict"
            || !self.cookie_name.starts_with("__Host-")
            || self.exposes_raw_oauth_tokens
        {
            return Err(BffDomainError::InsecureSessionPolicy);
        }
        Ok(())
    }

    /// Formats a hardened `Set-Cookie` header value carrying only an opaque BFF session ID.
    pub fn build_set_cookie_header(
        &self,
        opaque_session_id: &str,
    ) -> Result<String, BffDomainError> {
        self.validate()?;
        let sid = opaque_session_id.trim();
        if sid.is_empty()
            || sid.contains(';')
            || sid.contains('\r')
            || sid.contains('\n')
            || sid.contains(' ')
            || sid.contains("access_token")
            || sid.contains("refresh_token")
        {
            return Err(BffDomainError::InvalidSessionToken);
        }
        Ok(format!(
            "{}={sid}; HttpOnly; Secure; SameSite={}; Path=/",
            self.cookie_name, self.same_site
        ))
    }
}

/// RFC 7636 / OAuth 2.1 PKCE `S256` verifier-to-challenge validator.
#[derive(Debug, Clone, Copy)]
pub struct PkceS256;

impl PkceS256 {
    /// Verifies `BASE64URL-ENCODE(SHA256(ASCII(code_verifier))) == expected_challenge`.
    pub fn verify(code_verifier: &str, expected_challenge: &str) -> Result<(), BffDomainError> {
        let len = code_verifier.len();
        if !(43..=128).contains(&len) || !code_verifier.is_ascii() {
            return Err(BffDomainError::PkceVerificationFailed);
        }
        let digest = Sha256::digest(code_verifier.as_bytes());
        let computed = URL_SAFE_NO_PAD.encode(digest);
        if computed != expected_challenge.trim() {
            return Err(BffDomainError::PkceVerificationFailed);
        }
        Ok(())
    }
}

/// Phishing-resistant origin-bound WebAuthn Passkey login challenge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeyAuthChallenge {
    pub rp_id: String,
    pub origin: String,
    pub challenge_b64url: String,
    pub autocomplete_attr: &'static str,
}

impl PasskeyAuthChallenge {
    /// Constructs a WebAuthn passkey challenge enforcing `autocomplete="username webauthn"`.
    #[must_use]
    pub fn new(
        rp_id: impl Into<String>,
        origin: impl Into<String>,
        challenge_b64url: impl Into<String>,
    ) -> Self {
        Self {
            rp_id: rp_id.into(),
            origin: origin.into(),
            challenge_b64url: challenge_b64url.into(),
            autocomplete_attr: "username webauthn",
        }
    }

    /// Fails closed if the client's asserted origin does not match the expected RP origin.
    pub fn validate_origin(&self, asserted_origin: &str) -> Result<(), BffDomainError> {
        if asserted_origin.trim() != self.origin {
            return Err(BffDomainError::PasskeyOriginMismatch);
        }
        Ok(())
    }
}

/// OpenFGA Check consistency preference (`HIGHER_CONSISTENCY` required after ward Sign-Out).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthzCheckConsistency {
    MinimizeLatency,
    HigherConsistency,
}

impl AuthzCheckConsistency {
    /// Returns the OpenFGA wire enum value.
    #[must_use]
    pub const fn as_wire_str(self) -> &'static str {
        match self {
            Self::MinimizeLatency => "MINIMIZE_LATENCY",
            Self::HigherConsistency => "HIGHER_CONSISTENCY",
        }
    }
}

/// Ephemeral OpenFGA contextual tuple supplied at check time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextualTuple {
    pub user: String,
    pub relation: String,
    pub object: String,
}

/// Options governing OpenFGA ReBAC evaluation in `his-bff`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthzCheckOptions {
    pub consistency: AuthzCheckConsistency,
    pub contextual_tuples: Vec<ContextualTuple>,
    pub current_time_rfc3339: Option<String>,
}

impl AuthzCheckOptions {
    /// Enforces strongly consistent OpenFGA evaluation (mandatory after ward Sign-Out).
    #[must_use]
    pub fn higher_consistency() -> Self {
        Self {
            consistency: AuthzCheckConsistency::HigherConsistency,
            contextual_tuples: Vec::new(),
            current_time_rfc3339: Some(chrono::Utc::now().to_rfc3339()),
        }
    }

    /// Standard low-latency evaluation for steady-state reads.
    #[must_use]
    pub fn minimize_latency() -> Self {
        Self {
            consistency: AuthzCheckConsistency::MinimizeLatency,
            contextual_tuples: Vec::new(),
            current_time_rfc3339: Some(chrono::Utc::now().to_rfc3339()),
        }
    }
}

impl Default for AuthzCheckOptions {
    fn default() -> Self {
        Self::minimize_latency()
    }
}

/// Resource target evaluated against OpenFGA schema 1.1 (`<resource_type>:<id>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthzObject {
    pub resource_type: String,
    pub resource_id: String,
}

impl AuthzObject {
    /// Validates OpenFGA object syntax against known clinical and operational types.
    pub fn parse(resource_type: &str, resource_id: &str) -> Result<Self, BffDomainError> {
        const ALLOWED_TYPES: &[&str] = &[
            "patient_chart",
            "order",
            "mar_entry",
            "ward",
            "shift",
            "inventory_item",
            "philhealth_claim",
            "feature_flag",
        ];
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
#[async_trait::async_trait]
pub trait AuthzClient: Send + Sync {
    /// Evaluates `(can_view, can_edit, can_delete, can_share)` for `subject` on `object`.
    async fn evaluate_capabilities(
        &self,
        tenant_id: TenantId,
        subject_user_id: &str,
        object: &AuthzObject,
        options: AuthzCheckOptions,
    ) -> Result<CapabilityVector, BffDomainError>;

    /// Writes a shift-bound `active_shift_window` tuple to OpenFGA on Sign-In.
    async fn write_shift_tuple(
        &self,
        tenant_id: TenantId,
        shift_id: &str,
        subject_user_id: &str,
        relation: &str,
        shift_start_rfc3339: &str,
        duration_str: &str,
    ) -> Result<(), BffDomainError>;

    /// Deletes a shift-bound tuple from OpenFGA on Sign-Out.
    async fn delete_shift_tuple(
        &self,
        tenant_id: TenantId,
        shift_id: &str,
        subject_user_id: &str,
        relation: &str,
    ) -> Result<(), BffDomainError>;
}

/// Matchable domain errors for `his-bff`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum BffDomainError {
    #[error("missing or invalid tenant context")]
    InvalidTenantContext,
    #[error("unauthenticated session; valid encrypted BFF cookie required")]
    Unauthenticated,
    #[error("missing required X-Requested-With header on state-changing request")]
    MissingCsrfHeader,
    #[error("PKCE S256 verification failed")]
    PkceVerificationFailed,
    #[error("WebAuthn passkey origin mismatch")]
    PasskeyOriginMismatch,
    #[error("invalid or unsafe session token")]
    InvalidSessionToken,
    #[error("unsupported OpenFGA resource type")]
    UnsupportedAuthzResourceType,
    #[error("invalid resource identifier")]
    InvalidResourceId,
    #[error("session cookie policy violates zero-trust constraints")]
    InsecureSessionPolicy,
    #[error("OpenFGA authorization service unavailable")]
    AuthzUnavailable,
    #[error("shift duration must be 8 or 12 hours")]
    InvalidShiftDuration,
    #[error("forbidden by OpenFGA authorization policy")]
    Forbidden,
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

    #[test]
    fn hardened_cookie_policy_requires_samesite_strict_and_host_prefix() {
        let policy = SessionCookiePolicy::hardened();
        assert_eq!(policy.same_site, "Strict");
        assert_eq!(policy.cookie_name, "__Host-his_sid");

        let lax = SessionCookiePolicy {
            same_site: "Lax",
            ..policy.clone()
        };
        assert_eq!(lax.validate(), Err(BffDomainError::InsecureSessionPolicy));

        let unprefixed = SessionCookiePolicy {
            cookie_name: "his_sid",
            ..policy
        };
        assert_eq!(
            unprefixed.validate(),
            Err(BffDomainError::InsecureSessionPolicy)
        );
    }

    #[test]
    fn pkce_s256_and_set_cookie_enforce_zero_trust_invariants() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert_eq!(PkceS256::verify(verifier, challenge), Ok(()));
        assert_eq!(
            PkceS256::verify(
                "wrong_verifier_with_valid_length_12345678901234567",
                challenge
            ),
            Err(BffDomainError::PkceVerificationFailed)
        );

        let policy = SessionCookiePolicy::hardened();
        let cookie = policy
            .build_set_cookie_header("opaque-sid-9941")
            .expect("valid cookie");
        assert!(cookie.starts_with("__Host-his_sid=opaque-sid-9941;"));
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.contains("Secure"));
        assert!(cookie.contains("SameSite=Strict"));
        assert_eq!(
            policy.build_set_cookie_header("access_token=leak"),
            Err(BffDomainError::InvalidSessionToken)
        );

        let passkey = PasskeyAuthChallenge::new("his.local", "https://his.local", "abc");
        assert_eq!(passkey.autocomplete_attr, "username webauthn");
        assert_eq!(passkey.validate_origin("https://his.local"), Ok(()));
        assert_eq!(
            passkey.validate_origin("https://evil.example"),
            Err(BffDomainError::PasskeyOriginMismatch)
        );
    }
}
