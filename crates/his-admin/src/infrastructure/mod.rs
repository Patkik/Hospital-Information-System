//! PostgreSQL RLS contracts and repository skeleton for `his-admin`.

pub mod pg_repo;

use crate::domain::{AdminDomainError, FeatureFlagRepository, ModuleKey, RolloutState, TenantId};

/// Owned public-schema PostgreSQL tables for `his-admin`.
pub const OWNED_TABLES: &[&str] = &[
    "admin_module_registry",
    "tenant_feature_flags",
    "admin_feature_flag_audit",
];

/// Parameterized PostgreSQL statement binding fail-closed tenant RLS.
pub const RLS_SET_TENANT_SQL: &str = "SELECT set_config('app.current_tenant_id', $1::text, true)";

/// Placeholder PostgreSQL repository skeleton pending `sqlx` runtime pool wiring.
#[derive(Debug, Default)]
pub struct PostgresFeatureFlagRepository;

#[async_trait::async_trait]
impl FeatureFlagRepository for PostgresFeatureFlagRepository {
    async fn find_rollout(
        &self,
        _tenant: TenantId,
        _module: &ModuleKey,
    ) -> Result<Option<RolloutState>, AdminDomainError> {
        Err(AdminDomainError::PersistenceUnavailable)
    }
}
