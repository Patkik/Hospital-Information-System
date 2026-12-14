//! Live `TenantTx`-scoped PostgreSQL repository for `his-admin`.

use his_core::infrastructure::tenant_tx::{TenantTx, TenantTxError, resolve_module_state};
use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::{AdminDomainError, FeatureFlagRepository, ModuleKey, RolloutState, TenantId};

fn map_tx_err(err: TenantTxError) -> AdminDomainError {
    match err {
        TenantTxError::NilTenant => AdminDomainError::InvalidTenantContext,
        TenantTxError::Db(_) => AdminDomainError::PersistenceUnavailable,
    }
}

/// Live `TenantTx`-scoped PostgreSQL repository for `tenant_feature_flags`.
#[derive(Debug, Clone)]
pub struct PgFeatureFlagRepository {
    pool: PgPool,
}

impl PgFeatureFlagRepository {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Resolves a module rollout state directly from `Uuid` + `&str`, rejecting `Uuid::nil()`.
    pub async fn find_rollout_raw(
        &self,
        tenant_id: Uuid,
        module_key: &str,
    ) -> Result<Option<RolloutState>, AdminDomainError> {
        let tenant = TenantId::from_uuid(tenant_id)?;
        let module = ModuleKey::parse(module_key)?;
        self.find_rollout(tenant, &module).await
    }
}

#[async_trait::async_trait]
impl FeatureFlagRepository for PgFeatureFlagRepository {
    async fn find_rollout(
        &self,
        tenant: TenantId,
        module: &ModuleKey,
    ) -> Result<Option<RolloutState>, AdminDomainError> {
        let mut tx = TenantTx::begin(&self.pool, tenant.as_uuid())
            .await
            .map_err(map_tx_err)?;
        let flag = resolve_module_state(&mut tx, module.as_str())
            .await
            .map_err(map_tx_err)?;
        tx.commit().await.map_err(map_tx_err)?;
        flag.map(|row| RolloutState::parse(&row.rollout_state))
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use sqlx::postgres::PgPoolOptions;
    use uuid::Uuid;

    use super::PgFeatureFlagRepository;
    use crate::domain::AdminDomainError;

    #[tokio::test]
    async fn pg_admin_repo_rejects_nil_tenant_before_touching_pool() {
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://u:p@127.0.0.1:1/db")
            .expect("lazy pool");
        let repo = PgFeatureFlagRepository::new(pool);
        let err = repo.find_rollout_raw(Uuid::nil(), "philhealth.ecews").await;
        assert!(matches!(err, Err(AdminDomainError::InvalidTenantContext)));
    }
}
