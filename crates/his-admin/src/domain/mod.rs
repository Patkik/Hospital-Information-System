//! Framework-agnostic feature-flag rollout models, traits, and error enums for `his-admin`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Registered PhilHealth modules that MUST default to `STAGED_MOCK`.
pub const PHILHEALTH_MODULES: &[&str] = &[
    "philhealth.ecews",
    "philhealth.cf4_xml",
    "philhealth.eclaims",
    "philhealth.eccsa",
    "philhealth.acr_rates",
    "philhealth.yakap_v2",
];

/// Strongly-typed tenant boundary identifier (fail-closed: nil UUID is rejected).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TenantId(Uuid);

impl TenantId {
    /// Parses a non-nil tenant UUID.
    pub fn parse(raw: &str) -> Result<Self, AdminDomainError> {
        let parsed =
            Uuid::parse_str(raw.trim()).map_err(|_| AdminDomainError::InvalidTenantContext)?;
        if parsed.is_nil() {
            return Err(AdminDomainError::InvalidTenantContext);
        }
        Ok(Self(parsed))
    }

    /// Returns the underlying UUID.
    #[must_use]
    pub fn as_uuid(self) -> Uuid {
        self.0
    }

    /// Constructs from a verified non-nil UUID.
    pub fn from_uuid(id: Uuid) -> Result<Self, AdminDomainError> {
        if id.is_nil() {
            return Err(AdminDomainError::InvalidTenantContext);
        }
        Ok(Self(id))
    }
}

/// Staged rollout mode for PhilHealth and Admin-controlled capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum RolloutState {
    #[default]
    #[serde(rename = "STAGED_MOCK")]
    StagedMock,
    #[serde(rename = "PILOT")]
    Pilot,
    #[serde(rename = "LIVE")]
    Live,
}

impl RolloutState {
    /// Parses canonical uppercase rollout state strings.
    pub fn parse(raw: &str) -> Result<Self, AdminDomainError> {
        match raw.trim() {
            "STAGED_MOCK" => Ok(Self::StagedMock),
            "PILOT" => Ok(Self::Pilot),
            "LIVE" => Ok(Self::Live),
            _ => Err(AdminDomainError::InvalidRolloutState),
        }
    }

    /// Returns canonical uppercase string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StagedMock => "STAGED_MOCK",
            Self::Pilot => "PILOT",
            Self::Live => "LIVE",
        }
    }
}

/// Validated module registry key (`<domain>.<capability>`, lowercase ASCII/digits/`_`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModuleKey(String);

impl ModuleKey {
    /// Validates a dotted module registry key (`3..=64` chars, must contain `.`).
    pub fn parse(raw: &str) -> Result<Self, AdminDomainError> {
        let key = raw.trim();
        let valid_chars = key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.');
        if !(3..=64).contains(&key.len())
            || !valid_chars
            || !key.contains('.')
            || key.starts_with('.')
            || key.ends_with('.')
            || key.contains("..")
        {
            return Err(AdminDomainError::InvalidModuleKey);
        }
        Ok(Self(key.to_owned()))
    }

    /// Returns the canonical module key string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Guard enforcing zero outbound network calls or PHI transmission while in `STAGED_MOCK`.
#[derive(Debug, Clone, Copy)]
pub struct StagedMockGuard;

impl StagedMockGuard {
    /// Fails closed if an external HTTP adapter attempts execution under `STAGED_MOCK`.
    pub fn assert_external_call_allowed(state: RolloutState) -> Result<(), AdminDomainError> {
        if state == RolloutState::StagedMock {
            return Err(AdminDomainError::ExternalCallBlockedInStagedMock);
        }
        Ok(())
    }
}

/// Request to promote/demote a staged module rollout state; requires OpenFGA `feature_flag#can_toggle`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolloutTransitionRequest {
    pub tenant_id: TenantId,
    pub module_key: ModuleKey,
    pub from_state: RolloutState,
    pub target_state: RolloutState,
    pub actor_id: String,
    pub is_sys_admin_authorized: bool,
}

/// Immutable audit log entry generated on every rollout state transition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureFlagAuditRecord {
    pub tenant_id: TenantId,
    pub module_key: ModuleKey,
    pub from_state: RolloutState,
    pub to_state: RolloutState,
    pub actor_id: String,
    pub recorded_at: DateTime<Utc>,
}

/// Validates OpenFGA `sys_admin` capability and emits an immutable audit record.
pub fn authorize_transition(
    req: RolloutTransitionRequest,
    recorded_at: DateTime<Utc>,
) -> Result<FeatureFlagAuditRecord, AdminDomainError> {
    if !req.is_sys_admin_authorized {
        return Err(AdminDomainError::ForbiddenNotSysAdmin);
    }
    if req.actor_id.trim().is_empty() {
        return Err(AdminDomainError::InvalidActor);
    }
    Ok(FeatureFlagAuditRecord {
        tenant_id: req.tenant_id,
        module_key: req.module_key,
        from_state: req.from_state,
        to_state: req.target_state,
        actor_id: req.actor_id.trim().to_owned(),
        recorded_at,
    })
}

/// Framework-agnostic repository contract for tenant feature flags.
#[async_trait::async_trait]
pub trait FeatureFlagRepository: Send + Sync {
    /// Looks up the tenant's configured rollout state for `module`.
    async fn find_rollout(
        &self,
        tenant: TenantId,
        module: &ModuleKey,
    ) -> Result<Option<RolloutState>, AdminDomainError>;
}

/// Resolves the effective rollout state for `(tenant, module)`, defaulting fail-safe to `STAGED_MOCK`.
pub async fn resolve_rollout(
    repo: &dyn FeatureFlagRepository,
    tenant: TenantId,
    module: &ModuleKey,
) -> Result<RolloutState, AdminDomainError> {
    Ok(repo.find_rollout(tenant, module).await?.unwrap_or_default())
}

/// Matchable domain errors for `his-admin`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum AdminDomainError {
    #[error("missing or invalid tenant context")]
    InvalidTenantContext,
    #[error("invalid module key format")]
    InvalidModuleKey,
    #[error("invalid rollout state; expected STAGED_MOCK, PILOT, or LIVE")]
    InvalidRolloutState,
    #[error("module key not found in admin registry")]
    ModuleNotFound,
    #[error("only tenant sys_admin with feature_flag#can_toggle may alter rollout state")]
    ForbiddenNotSysAdmin,
    #[error("actor identifier is required for audit trail")]
    InvalidActor,
    #[error("external network call blocked while module is in STAGED_MOCK mode")]
    ExternalCallBlockedInStagedMock,
    #[error("admin persistence unavailable")]
    PersistenceUnavailable,
}

#[cfg(test)]
mod tests {
    use super::*;

    struct EmptyFlagRepo;

    #[async_trait::async_trait]
    impl FeatureFlagRepository for EmptyFlagRepo {
        async fn find_rollout(
            &self,
            _tenant: TenantId,
            _module: &ModuleKey,
        ) -> Result<Option<RolloutState>, AdminDomainError> {
            Ok(None)
        }
    }

    #[test]
    fn philhealth_staged_mock_is_default_rollout_state() {
        assert_eq!(RolloutState::default(), RolloutState::StagedMock);
        assert_eq!(RolloutState::default().as_str(), "STAGED_MOCK");
    }

    #[tokio::test]
    async fn philhealth_staged_mock_applies_when_no_tenant_flag_exists() {
        let tenant = TenantId::parse("11111111-1111-4111-8111-111111111111").expect("tenant");
        let module = ModuleKey::parse("philhealth.ecews").expect("module");
        let resolved = resolve_rollout(&EmptyFlagRepo, tenant, &module)
            .await
            .expect("resolve");
        assert_eq!(resolved, RolloutState::StagedMock);
    }

    #[test]
    fn philhealth_staged_mock_rollout_state_round_trips() {
        for state in [
            RolloutState::StagedMock,
            RolloutState::Pilot,
            RolloutState::Live,
        ] {
            assert_eq!(RolloutState::parse(state.as_str()), Ok(state));
        }
        assert_eq!(
            RolloutState::parse("PRODUCTION"),
            Err(AdminDomainError::InvalidRolloutState)
        );
    }

    #[test]
    fn philhealth_staged_mock_guard_blocks_external_calls_and_requires_sys_admin() {
        assert_eq!(
            StagedMockGuard::assert_external_call_allowed(RolloutState::StagedMock),
            Err(AdminDomainError::ExternalCallBlockedInStagedMock)
        );
        assert_eq!(
            StagedMockGuard::assert_external_call_allowed(RolloutState::Pilot),
            Ok(())
        );

        let tenant = TenantId::parse("11111111-1111-4111-8111-111111111111").expect("tenant");
        let module = ModuleKey::parse("philhealth.ecews").expect("module");
        let denied = authorize_transition(
            RolloutTransitionRequest {
                tenant_id: tenant,
                module_key: module.clone(),
                from_state: RolloutState::StagedMock,
                target_state: RolloutState::Pilot,
                actor_id: "user:admin_a".to_owned(),
                is_sys_admin_authorized: false,
            },
            Utc::now(),
        );
        assert_eq!(denied, Err(AdminDomainError::ForbiddenNotSysAdmin));

        let audit = authorize_transition(
            RolloutTransitionRequest {
                tenant_id: tenant,
                module_key: module,
                from_state: RolloutState::StagedMock,
                target_state: RolloutState::Pilot,
                actor_id: "user:sysadm_a".to_owned(),
                is_sys_admin_authorized: true,
            },
            Utc::now(),
        )
        .expect("sys_admin transition succeeds");
        assert_eq!(audit.to_state, RolloutState::Pilot);
    }

    #[tokio::test]
    async fn philhealth_staged_mock_registry_keys_match_canonical_catalog() {
        let tenant = TenantId::parse("11111111-1111-4111-8111-111111111111").expect("tenant");
        assert_eq!(PHILHEALTH_MODULES.len(), 6);
        for key in PHILHEALTH_MODULES {
            let parsed = ModuleKey::parse(key).expect("canonical PhilHealth module key");
            let state = resolve_rollout(&EmptyFlagRepo, tenant, &parsed)
                .await
                .expect("resolve");
            assert_eq!(state, RolloutState::StagedMock);
        }
    }
}
