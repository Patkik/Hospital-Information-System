//! Live `TenantTx`-scoped PostgreSQL repository for `his-billing`.

use his_core::infrastructure::tenant_tx::{TenantTx, TenantTxError};
use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::{BillingAccountId, BillingAccountRepository, BillingDomainError, TenantId};

fn map_tx_err(err: TenantTxError) -> BillingDomainError {
    match err {
        TenantTxError::NilTenant => BillingDomainError::InvalidTenantContext,
        TenantTxError::Db(_) => BillingDomainError::PersistenceUnavailable,
    }
}

/// Live `TenantTx`-scoped PostgreSQL repository for `billing_accounts` and `diagnosis_pointer_links`.
#[derive(Debug, Clone)]
pub struct PgBillingAccountRepository {
    pool: PgPool,
}

impl PgBillingAccountRepository {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Checks whether a billing account exists inside `(tenant_id, account_id)`.
    pub async fn account_exists_raw(
        &self,
        tenant_id: Uuid,
        account_id: Uuid,
    ) -> Result<bool, BillingDomainError> {
        let tenant = TenantId::from_uuid(tenant_id)?;
        if account_id.is_nil() {
            return Err(BillingDomainError::InvalidAccountId);
        }
        let account = BillingAccountId::parse(&account_id.to_string())?;
        self.account_exists(tenant, account).await
    }

    /// Persists validated CPT + ICD-10-CM diagnosis pointer links inside `TenantTx`.
    pub async fn persist_diagnosis_pointer_links(
        &self,
        tenant_id: TenantId,
        account_id: BillingAccountId,
        cpt_code: &str,
        modifier_2digit: Option<&str>,
        icd10_codes: &[String],
    ) -> Result<Uuid, BillingDomainError> {
        let mut tx = TenantTx::begin(&self.pool, tenant_id.as_uuid())
            .await
            .map_err(map_tx_err)?;
        let link_id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.diagnosis_pointer_links
                (tenant_id, billing_account_id, cpt_code, modifier_2digit, icd10_codes)
             VALUES ($1, $2, $3, $4, $5)
             RETURNING link_id",
        )
        .bind(tenant_id.as_uuid())
        .bind(account_id.as_uuid())
        .bind(cpt_code)
        .bind(modifier_2digit)
        .bind(icd10_codes)
        .fetch_one(tx.as_mut())
        .await
        .map_err(|_| BillingDomainError::PersistenceUnavailable)?;
        tx.commit().await.map_err(map_tx_err)?;
        Ok(link_id)
    }
}

#[async_trait::async_trait]
impl BillingAccountRepository for PgBillingAccountRepository {
    async fn account_exists(
        &self,
        tenant_id: TenantId,
        account_id: BillingAccountId,
    ) -> Result<bool, BillingDomainError> {
        let mut tx = TenantTx::begin(&self.pool, tenant_id.as_uuid())
            .await
            .map_err(map_tx_err)?;

        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1 FROM public.billing_accounts
                WHERE tenant_id = $1 AND account_id = $2
            )",
        )
        .bind(tenant_id.as_uuid())
        .bind(account_id.as_uuid())
        .fetch_one(tx.as_mut())
        .await
        .map_err(|_| BillingDomainError::PersistenceUnavailable)?;

        tx.commit().await.map_err(map_tx_err)?;
        Ok(exists)
    }
}

#[cfg(test)]
mod tests {
    use sqlx::postgres::PgPoolOptions;
    use uuid::Uuid;

    use super::PgBillingAccountRepository;
    use crate::domain::BillingDomainError;

    #[tokio::test]
    async fn pg_billing_repo_rejects_nil_tenant_before_touching_pool() {
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://u:p@127.0.0.1:1/db")
            .expect("lazy pool");
        let repo = PgBillingAccountRepository::new(pool);
        let err = repo.account_exists_raw(Uuid::nil(), Uuid::new_v4()).await;
        assert!(matches!(err, Err(BillingDomainError::InvalidTenantContext)));
    }
}
