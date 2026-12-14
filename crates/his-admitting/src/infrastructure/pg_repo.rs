//! Live `TenantTx`-scoped PostgreSQL repository for `his-admitting`.

use his_core::infrastructure::tenant_tx::{TenantTx, TenantTxError};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::domain::{
    AdmittingDomainError, EncounterAccountNumber, Mrn, PatientAdmittingRepository,
    PatientChartSummary, TenantId,
};

fn map_tx_err(err: TenantTxError) -> AdmittingDomainError {
    match err {
        TenantTxError::NilTenant => AdmittingDomainError::InvalidTenantContext,
        TenantTxError::Db(_) => AdmittingDomainError::PersistenceUnavailable,
    }
}

#[derive(Debug, FromRow)]
struct PatientRow {
    mrn: String,
}

/// Live `TenantTx`-scoped PostgreSQL repository for `patient_records` and `encounters`.
#[derive(Debug, Clone)]
pub struct PgPatientAdmittingRepository {
    pool: PgPool,
}

impl PgPatientAdmittingRepository {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Looks up a patient summary by raw tenant UUID and MRN string, failing closed on `Uuid::nil()`.
    pub async fn find_summary_by_mrn_raw(
        &self,
        tenant_id: Uuid,
        mrn: &str,
    ) -> Result<Option<PatientChartSummary>, AdmittingDomainError> {
        let tenant = TenantId::from_uuid(tenant_id)?;
        let parsed_mrn = Mrn::parse(mrn)?;
        self.find_summary_by_mrn(tenant, &parsed_mrn).await
    }
}

#[async_trait::async_trait]
impl PatientAdmittingRepository for PgPatientAdmittingRepository {
    async fn find_summary_by_mrn(
        &self,
        tenant_id: TenantId,
        mrn: &Mrn,
    ) -> Result<Option<PatientChartSummary>, AdmittingDomainError> {
        let mut tx = TenantTx::begin(&self.pool, tenant_id.as_uuid())
            .await
            .map_err(map_tx_err)?;

        let patient: Option<PatientRow> = sqlx::query_as(
            "SELECT mrn FROM public.patient_records WHERE tenant_id = $1 AND mrn = $2 LIMIT 1",
        )
        .bind(tenant_id.as_uuid())
        .bind(mrn.as_str())
        .fetch_optional(tx.as_mut())
        .await
        .map_err(|_| AdmittingDomainError::PersistenceUnavailable)?;

        let Some(p_row) = patient else {
            tx.commit().await.map_err(map_tx_err)?;
            return Ok(None);
        };

        let latest_account: Option<String> = sqlx::query_scalar(
            "SELECT e.account_no
             FROM public.encounters e
             JOIN public.patient_records p ON p.patient_id = e.patient_id
             WHERE e.tenant_id = $1 AND p.mrn = $2
             ORDER BY e.admitted_at DESC
             LIMIT 1",
        )
        .bind(tenant_id.as_uuid())
        .bind(mrn.as_str())
        .fetch_optional(tx.as_mut())
        .await
        .map_err(|_| AdmittingDomainError::PersistenceUnavailable)?;

        tx.commit().await.map_err(map_tx_err)?;

        let encounter_account = latest_account
            .as_deref()
            .map(EncounterAccountNumber::parse)
            .transpose()?;

        Ok(Some(PatientChartSummary {
            tenant_id,
            mrn: Mrn::parse(&p_row.mrn)?,
            encounter_account,
            guarantor_verified: false,
        }))
    }
}

#[cfg(test)]
mod tests {
    use sqlx::postgres::PgPoolOptions;
    use uuid::Uuid;

    use crate::{
        domain::AdmittingDomainError, infrastructure::pg_repo::PgPatientAdmittingRepository,
    };

    #[tokio::test]
    async fn pg_admitting_repo_rejects_nil_tenant_before_touching_pool() {
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://u:p@127.0.0.1:1/db")
            .expect("lazy pool");
        let repo = PgPatientAdmittingRepository::new(pool);
        let err = repo
            .find_summary_by_mrn_raw(Uuid::nil(), "MRN-8849201")
            .await;
        assert!(matches!(
            err,
            Err(AdmittingDomainError::InvalidTenantContext)
        ));
    }
}
