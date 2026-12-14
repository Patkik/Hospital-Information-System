//! Framework-agnostic FHIR R4, SMART v2.2.0, HL7 v2, CDS Hooks, FHIRcast, and YAKAP 2.0 domain models.

use std::collections::BTreeSet;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use his_admin::domain::RolloutState;
use his_core::domain::{SmartClientAssertionClaims, philhealth::PhilHealthPin};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

/// Canonical FHIR R4 CPT URL coding system.
pub const CPT_SYSTEM_URL: &str = "http://www.ama-assn.org/go/cpt";

/// Canonical HL7/FHIR CPT OID coding system (must be supported alongside URL).
pub const CPT_SYSTEM_OID: &str = "urn:oid:2.16.840.1.113883.6.12";

/// Minimum required cryptographic entropy for OAuth `state` parameter (SMART v2.2.0).
pub const MIN_STATE_ENTROPY_BITS: u16 = 122;

/// Minimum base64url characters corresponding to >= 122 bits (`ceil(122/6) = 21`).
pub const MIN_STATE_B64URL_LEN: usize = 21;

/// Maximum lifetime in seconds for SMART Backend Services `private_key_jwt` assertions (~5 min).
pub const MAX_BACKEND_JWT_LIFETIME_SECS: i64 = 300;

/// Strongly-typed tenant boundary identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TenantId(Uuid);

impl TenantId {
    /// Parses a non-nil tenant UUID.
    pub fn parse(raw: &str) -> Result<Self, InteropDomainError> {
        let parsed =
            Uuid::parse_str(raw.trim()).map_err(|_| InteropDomainError::InvalidTenantContext)?;
        if parsed.is_nil() {
            return Err(InteropDomainError::InvalidTenantContext);
        }
        Ok(Self(parsed))
    }
}

impl std::fmt::Display for TenantId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Supported HL7 v2 real-time messaging families (`ADT`, `ORM^O01`, `ORU^R01`, `MDM^T02`, `DFT`, `ZPM`, `SSU^U03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Hl7V2MessageFamily {
    Adt,
    Orm,
    Oru,
    Mdm,
    Dft,
    Zpm,
    SsuU03,
}

/// Returns `true` for either canonical CPT coding system URI (URL or OID).
#[must_use]
pub fn is_cpt_system(uri: &str) -> bool {
    let trimmed = uri.trim();
    trimmed == CPT_SYSTEM_URL || trimmed == CPT_SYSTEM_OID
}

/// Validates SMART v2.2.0 `state` entropy (>= 122 bits) and exact equality.
pub fn validate_smart_state(expected: &str, received: &str) -> Result<(), InteropDomainError> {
    let exp = expected.trim();
    let rec = received.trim();
    if exp.len() < MIN_STATE_B64URL_LEN
        || !exp
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        || exp != rec
    {
        return Err(InteropDomainError::InvalidOrReplayedState);
    }
    Ok(())
}

/// Verifies OAuth 2.1 / SMART v2.2.0 PKCE `S256` (`plain` is rejected fail-closed).
pub fn verify_smart_pkce_s256(
    code_verifier: &str,
    expected_challenge: &str,
    method: &str,
) -> Result<(), InteropDomainError> {
    if method != "S256" || !(43..=128).contains(&code_verifier.len()) || !code_verifier.is_ascii() {
        return Err(InteropDomainError::PkceMismatch);
    }
    let digest = Sha256::digest(code_verifier.as_bytes());
    let computed = URL_SAFE_NO_PAD.encode(digest);
    if computed != expected_challenge.trim() {
        return Err(InteropDomainError::PkceMismatch);
    }
    Ok(())
}

/// Result of runtime SMART scope-diffing against silent EHR downscoping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeDiffResult {
    pub granted: Vec<String>,
    pub downscoped_omitted: Vec<String>,
}

/// Compares requested SMART scopes against the token endpoint's actually granted `scope` string.
#[must_use]
pub fn diff_granted_scopes(requested: &[&str], granted_raw: &str) -> ScopeDiffResult {
    let granted_set: BTreeSet<&str> = granted_raw.split_whitespace().collect();
    let mut granted = Vec::new();
    let mut downscoped_omitted = Vec::new();
    for req in requested {
        if granted_set.contains(req) {
            granted.push((*req).to_owned());
        } else {
            downscoped_omitted.push((*req).to_owned());
        }
    }
    ScopeDiffResult {
        granted,
        downscoped_omitted,
    }
}

/// Validates SMART Backend Services `private_key_jwt` claims (`aud`, lifetime <= 300s, expiry, and `jti` replay).
pub fn validate_backend_jwt_claims(
    claims: &SmartClientAssertionClaims,
    expected_aud: &str,
    now_epoch: i64,
    seen_jtis: &[&str],
) -> Result<(), InteropDomainError> {
    if claims.aud != expected_aud {
        return Err(InteropDomainError::InvalidAssertionAudience);
    }
    if claims.exp <= now_epoch || claims.nbf > now_epoch {
        return Err(InteropDomainError::ExpiredClientAssertion);
    }
    if claims.exp - claims.iat > MAX_BACKEND_JWT_LIFETIME_SECS {
        return Err(InteropDomainError::ClientAssertionLifetimeExceeded);
    }
    if claims.jti.trim().is_empty() || seen_jtis.contains(&claims.jti.as_str()) {
        return Err(InteropDomainError::ReplayedAssertionJti);
    }
    Ok(())
}

/// Computes proactive refresh threshold (75–85% TTL with `[30, 90]`s jitter) matching `SmartTokenBroker`.
#[must_use]
pub fn proactive_refresh_lead_seconds(ttl_seconds: i64, jitter_seconds: i64) -> i64 {
    (ttl_seconds / 5) + jitter_seconds.clamp(30, 90)
}

/// Supported CDS Hooks trigger contexts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CdsHooksHookType {
    PatientView,
    OrderSelect,
    OrderSign,
}

/// Single-action CDS Hooks suggestion (rejects multi-action bundles).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CdsHooksSuggestion {
    pub label: String,
    pub actions: Vec<String>,
}

impl CdsHooksSuggestion {
    /// Enforces strictly one atomic action per CDS Hooks suggestion.
    pub fn validate(&self) -> Result<(), InteropDomainError> {
        if self.label.trim().is_empty() || self.actions.len() != 1 {
            return Err(InteropDomainError::CdsSuggestionMustBeSingleAction);
        }
        Ok(())
    }
}

/// FHIRcast WebSocket synchronization topics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FhirCastEventType {
    PatientOpen,
    ImagingStudyOpen,
}

/// Epic-aligned US Core v6.1.0+ FHIR R4 resource types exposed by `his-interop`.
pub const EPIC_US_CORE_RESOURCES: &[&str] = &[
    "Patient",
    "Encounter",
    "Condition",
    "Observation",
    "MedicationRequest",
    "MedicationAdministration",
    "AllergyIntolerance",
    "DiagnosticReport",
    "DocumentReference",
    "Specimen",
    "Device",
];

/// Returns `true` when `resource_type` is an allowed Epic-aligned FHIR R4 resource.
#[must_use]
pub fn is_supported_fhir_resource(resource_type: &str) -> bool {
    EPIC_US_CORE_RESOURCES.contains(&resource_type)
}

/// FHIR R4 Searchset `Bundle` envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FhirBundle {
    #[serde(rename = "resourceType")]
    pub resource_type: &'static str,
    #[serde(rename = "type")]
    pub bundle_type: &'static str,
    pub total: usize,
    pub entry: Vec<serde_json::Value>,
}

/// CDS Hooks card returned by `/cds-services/{hook_id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CdsHooksCard {
    pub summary: String,
    pub indicator: &'static str,
    pub suggestions: Vec<CdsHooksSuggestion>,
}

/// Inbound CDS Hooks request payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CdsHooksRequest {
    pub hook: String,
    #[serde(rename = "hookInstance")]
    pub hook_instance: String,
    pub context: serde_json::Value,
}

/// FHIRcast WebSocket/event synchronization notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FhirCastNotification {
    pub topic: String,
    pub event: FhirCastEventType,
    pub context_resource_id: String,
}

/// Async FHIR Bulk `$export` (`Group/{id}/$export`) NDJSON request model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkExportRequest {
    pub group_id: String,
    pub output_format: &'static str,
}

impl BulkExportRequest {
    /// Constructs a canonical NDJSON Bulk FHIR `$export` request.
    pub fn new(group_id: impl Into<String>) -> Result<Self, InteropDomainError> {
        let gid = group_id.into();
        if gid.trim().is_empty() {
            return Err(InteropDomainError::InvalidFhirResourceId);
        }
        Ok(Self {
            group_id: gid.trim().to_owned(),
            output_format: "application/fhir+ndjson",
        })
    }
}

/// PhilHealth YAKAP API 2.0 primary care benefit packages (transitioning Jan 1, 2027).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum YakapBenefitPackage {
    Konsulta,
    Gamot,
    Laboratoryo,
    Screen,
}

/// PhilHealth YAKAP 2.0 PCU transaction staged in `STAGED_MOCK` mode until rollout promotion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YakapPcuTransaction {
    pub pcu_tx_no: String,
    pub pin: PhilHealthPin,
    pub package: YakapBenefitPackage,
    pub tranche: u8,
    pub rollout_state: RolloutState,
}

impl YakapPcuTransaction {
    /// Validates 3-tranche capitation index (`1..=3`) and emits deterministic `STAGED_MOCK` response.
    pub fn stage_mock(
        pin: PhilHealthPin,
        package: YakapBenefitPackage,
        tranche: u8,
    ) -> Result<Self, InteropDomainError> {
        if !(1..=3).contains(&tranche) {
            return Err(InteropDomainError::InvalidYakapTranche);
        }
        let pcu_tx_no = format!("STAGED-YAKAP-T{tranche}-{}", pin.last_four_digits());
        Ok(Self {
            pcu_tx_no,
            pin,
            package,
            tranche,
            rollout_state: RolloutState::StagedMock,
        })
    }
}

/// SMART App Launch v2.2.0 context prefix (`patient`, `user`, or `system`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmartScopeContext {
    Patient,
    User,
    System,
}

/// Validated SMART v2.2.0 granular scope:
/// `[patient|user|system]/[Resource|*].[cruds]?[param=value]` with strict `cruds` order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartScope {
    pub context: SmartScopeContext,
    pub resource: String,
    pub interactions: String,
    pub filter_query: Option<String>,
}

impl SmartScope {
    /// Parses and validates strict SMART v2.2.0 scope grammar and `cruds` ordering.
    pub fn parse(raw: &str) -> Result<Self, InteropDomainError> {
        let (ctx_str, rest) = raw
            .split_once('/')
            .ok_or(InteropDomainError::InvalidSmartScope)?;
        let context = match ctx_str {
            "patient" => SmartScopeContext::Patient,
            "user" => SmartScopeContext::User,
            "system" => SmartScopeContext::System,
            _ => return Err(InteropDomainError::InvalidSmartScope),
        };

        let (resource, perms_and_query) = rest
            .split_once('.')
            .ok_or(InteropDomainError::InvalidSmartScope)?;
        if resource.is_empty()
            || (resource != "*" && !resource.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return Err(InteropDomainError::InvalidSmartScope);
        }

        let (interactions, filter_query) = match perms_and_query.split_once('?') {
            Some((perms, query)) if !query.is_empty() && query.contains('=') => {
                (perms, Some(query.to_owned()))
            }
            Some(_) => return Err(InteropDomainError::InvalidSmartScope),
            None => (perms_and_query, None),
        };

        if !is_strict_cruds_order(interactions) {
            return Err(InteropDomainError::InvalidSmartScopeOrdering);
        }

        Ok(Self {
            context,
            resource: resource.to_owned(),
            interactions: interactions.to_owned(),
            filter_query,
        })
    }
}

/// Semantic SMART v2.2.0 scope matcher supporting `*` wildcards, `.cruds` subsets, and optional query filters.
#[must_use]
pub fn smart_scope_allows(
    granted_raw: &str,
    resource_type: &str,
    required_interaction: char,
    required_filter: Option<&str>,
) -> bool {
    let trimmed = granted_raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    for token in trimmed.split_whitespace() {
        let Ok(scope) = SmartScope::parse(token) else {
            continue;
        };
        let resource_matches = scope.resource == "*" || scope.resource == resource_type;
        let interaction_matches = scope.interactions.contains(required_interaction);
        let filter_matches = match (&scope.filter_query, required_filter) {
            (None, _) => true,
            (Some(scope_q), Some(req_q)) => scope_q == req_q,
            (Some(_), None) => false,
        };
        if resource_matches && interaction_matches && filter_matches {
            return true;
        }
    }
    false
}

fn is_strict_cruds_order(perms: &str) -> bool {
    const CANONICAL: &[u8] = b"cruds";
    if perms.is_empty() || perms.len() > CANONICAL.len() {
        return false;
    }
    let mut cursor = 0usize;
    for byte in perms.bytes() {
        let Some(pos) = CANONICAL.iter().position(|&c| c == byte) else {
            return false;
        };
        if pos < cursor {
            return false;
        }
        cursor = pos + 1;
    }
    true
}

/// Framework-agnostic repository contract for FHIR/HL7 interop audit logs and endpoints.
pub trait InteropEndpointRepository: Send + Sync {
    /// Looks up whether a tenant has registered a SMART client identifier.
    fn client_registered(
        &self,
        tenant_id: TenantId,
        client_id: &str,
    ) -> Result<bool, InteropDomainError>;
}

/// Matchable domain errors for `his-interop`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum InteropDomainError {
    #[error("missing or invalid tenant context")]
    InvalidTenantContext,
    #[error("invalid SMART v2.2.0 scope syntax")]
    InvalidSmartScope,
    #[error("SMART v2.2.0 interactions must follow strict non-repeating 'cruds' order")]
    InvalidSmartScopeOrdering,
    #[error("SMART OAuth state missing, mismatched, or below 122-bit entropy")]
    InvalidOrReplayedState,
    #[error("SMART PKCE S256 verification failed")]
    PkceMismatch,
    #[error("private_key_jwt audience does not match token_endpoint")]
    InvalidAssertionAudience,
    #[error("private_key_jwt assertion is expired or not yet valid")]
    ExpiredClientAssertion,
    #[error("private_key_jwt assertion lifetime exceeds 300 seconds")]
    ClientAssertionLifetimeExceeded,
    #[error("private_key_jwt jti replay detected")]
    ReplayedAssertionJti,
    #[error("CDS Hooks suggestion must contain exactly one atomic action")]
    CdsSuggestionMustBeSingleAction,
    #[error("YAKAP 2.0 capitation tranche must be 1..=3")]
    InvalidYakapTranche,
    #[error("invalid FHIR resource identifier")]
    InvalidFhirResourceId,
    #[error("unsupported FHIR R4 resource type")]
    UnsupportedFhirResource,
    #[error("SMART v2.2.0 scope does not permit this FHIR operation")]
    SmartScopeDenied,
    #[error("Bulk FHIR $export requires Prefer: respond-async header")]
    InvalidBulkExportPrefer,
    #[error("interop persistence unavailable")]
    PersistenceUnavailable,
}

#[cfg(test)]
mod tests {
    use super::*;
    use his_core::infrastructure::token_broker::TokenBrokerError;

    #[test]
    fn smart_scope_enforces_strict_cruds_order_and_filter_syntax() {
        let ok = SmartScope::parse("patient/Observation.rs?category=vital-signs")
            .expect("valid SMART v2.2.0 scope");
        assert_eq!(ok.context, SmartScopeContext::Patient);
        assert_eq!(ok.resource, "Observation");
        assert_eq!(ok.interactions, "rs");
        assert_eq!(ok.filter_query.as_deref(), Some("category=vital-signs"));

        assert_eq!(
            SmartScope::parse("patient/Observation.sr"),
            Err(InteropDomainError::InvalidSmartScopeOrdering)
        );
        assert_eq!(
            SmartScope::parse("patient/Observation.dus"),
            Err(InteropDomainError::InvalidSmartScopeOrdering)
        );
        assert_eq!(
            SmartScope::parse("patient/Observation.rr"),
            Err(InteropDomainError::InvalidSmartScopeOrdering)
        );
        assert_eq!(
            SmartScope::parse("admin/Patient.r"),
            Err(InteropDomainError::InvalidSmartScope)
        );
    }

    #[test]
    fn smart_v22_rejects_short_or_mismatched_state() {
        let strong = "AbCdEfGhIjKlMnOpQrStUvWx";
        assert_eq!(validate_smart_state(strong, strong), Ok(()));
        assert_eq!(
            validate_smart_state("short_state", "short_state"),
            Err(InteropDomainError::InvalidOrReplayedState)
        );
        assert_eq!(
            validate_smart_state(strong, "DifferentStateValue123456"),
            Err(InteropDomainError::InvalidOrReplayedState)
        );
    }

    #[test]
    fn smart_v22_rejects_plain_and_mismatched_pkce_s256() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert_eq!(verify_smart_pkce_s256(verifier, challenge, "S256"), Ok(()));
        assert_eq!(
            verify_smart_pkce_s256(verifier, verifier, "plain"),
            Err(InteropDomainError::PkceMismatch)
        );
        assert_eq!(
            verify_smart_pkce_s256(
                "wrong_verifier_with_valid_length_12345678901234567",
                challenge,
                "S256"
            ),
            Err(InteropDomainError::PkceMismatch)
        );
    }

    #[test]
    fn smart_v22_handles_silent_server_downscoping() {
        let diff = diff_granted_scopes(
            &[
                "patient/Patient.rs",
                "patient/Observation.rs",
                "user/MedicationRequest.cud",
            ],
            "patient/Patient.rs patient/Observation.rs",
        );
        assert_eq!(
            diff.granted,
            vec!["patient/Patient.rs", "patient/Observation.rs"]
        );
        assert_eq!(diff.downscoped_omitted, vec!["user/MedicationRequest.cud"]);
    }

    #[test]
    fn smart_v22_rejects_expired_wrong_aud_or_replayed_jti_assertion() {
        let aud = "https://his.local/api/v1/interop/oauth/token";
        let base = SmartClientAssertionClaims {
            iss: "client-1".to_owned(),
            sub: "client-1".to_owned(),
            aud: aud.to_owned(),
            jti: "jti-001".to_owned(),
            iat: 1_000,
            nbf: 1_000,
            exp: 1_300,
        };
        assert_eq!(validate_backend_jwt_claims(&base, aud, 1_100, &[]), Ok(()));
        assert_eq!(
            validate_backend_jwt_claims(&base, "https://evil.example/token", 1_100, &[]),
            Err(InteropDomainError::InvalidAssertionAudience)
        );
        assert_eq!(
            validate_backend_jwt_claims(&base, aud, 1_300, &[]),
            Err(InteropDomainError::ExpiredClientAssertion)
        );
        assert_eq!(
            validate_backend_jwt_claims(&base, aud, 1_100, &["jti-001"]),
            Err(InteropDomainError::ReplayedAssertionJti)
        );
    }

    #[test]
    fn smart_v22_enforces_single_action_cds_hooks_and_dual_cpt_systems() {
        assert!(is_cpt_system(CPT_SYSTEM_URL));
        assert!(is_cpt_system(CPT_SYSTEM_OID));
        assert!(!is_cpt_system("http://loinc.org"));

        let single = CdsHooksSuggestion {
            label: "Open Sepsis Order Set".to_owned(),
            actions: vec!["create-order:sepsis-bundle".to_owned()],
        };
        assert_eq!(single.validate(), Ok(()));

        let multi = CdsHooksSuggestion {
            label: "Bundled Orders".to_owned(),
            actions: vec!["a1".to_owned(), "a2".to_owned()],
        };
        assert_eq!(
            multi.validate(),
            Err(InteropDomainError::CdsSuggestionMustBeSingleAction)
        );
    }

    #[test]
    fn smart_v22_yakap_2_0_defaults_to_staged_mock_with_valid_pin() {
        let pin = PhilHealthPin::parse("12-345678901-2").expect("pin");
        let tx = YakapPcuTransaction::stage_mock(pin, YakapBenefitPackage::Konsulta, 1)
            .expect("yakap staged mock");
        assert_eq!(tx.rollout_state, RolloutState::StagedMock);
        assert_eq!(tx.pcu_tx_no, "STAGED-YAKAP-T1-9012");
    }

    #[test]
    fn token_broker_proactive_refresh_window_and_cas_fencing_contract() {
        // 3600s TTL -> 20% = 720s remaining (80% elapsed) + jitter clamped to [30, 90]
        assert_eq!(proactive_refresh_lead_seconds(3600, 5), 750);
        assert_eq!(proactive_refresh_lead_seconds(3600, 120), 810);

        let conn_id = Uuid::new_v4();
        let fam_id = Uuid::new_v4();
        let cas_err = TokenBrokerError::CasConflict(conn_id);
        let reuse_err = TokenBrokerError::RefreshTokenReuseDetected { family_id: fam_id };
        assert!(cas_err.to_string().contains("CAS conflict"));
        assert!(reuse_err.to_string().contains("family revoked"));
    }
}
