//! Live `TenantTx`-scoped PostgreSQL repository for `his-charting`.

use chrono::{DateTime, Duration, Utc};
use his_core::infrastructure::tenant_tx::{TenantTx, TenantTxError};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::domain::{
    AuditedNursingHandoff, ChartingDomainError, ShiftWindow, TenantId, WardId, WardShiftRepository,
};

fn map_tx_err(err: TenantTxError) -> ChartingDomainError {
    match err {
        TenantTxError::NilTenant => ChartingDomainError::InvalidTenantContext,
        TenantTxError::Db(_) => ChartingDomainError::PersistenceUnavailable,
    }
}

#[derive(Debug, FromRow)]
struct ActiveShiftRow {
    signed_in_at: DateTime<Utc>,
    shift_duration_seconds: i32,
}

/// Live `TenantTx`-scoped PostgreSQL repository for `wards`, `shift_assignments`, and `nursing_handoffs`.
#[derive(Debug, Clone)]
pub struct PgWardShiftRepository {
    pool: PgPool,
}

impl PgWardShiftRepository {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Looks up the latest active shift window for `(tenant_id, ward_slug)`.
    pub async fn find_active_shift_raw(
        &self,
        tenant_id: Uuid,
        ward_slug: &str,
    ) -> Result<Option<ShiftWindow>, ChartingDomainError> {
        let tenant = TenantId::from_uuid(tenant_id)?;
        let ward = WardId::parse(ward_slug)?;
        self.find_active_shift(tenant, &ward).await
    }

    /// Persists an audited 8h/12h nursing handoff record inside a `TenantTx`.
    pub async fn persist_nursing_handoff(
        &self,
        tenant_id: TenantId,
        encounter_id: Uuid,
        author_id: Uuid,
        handoff: &AuditedNursingHandoff,
    ) -> Result<Uuid, ChartingDomainError> {
        if handoff.shift_hours != 8 && handoff.shift_hours != 12 {
            return Err(ChartingDomainError::InvalidShiftHours);
        }
        let summary_json =
            serde_json::to_value(handoff).map_err(|_| ChartingDomainError::IncompleteCf4Summary)?;
        let mut tx = TenantTx::begin(&self.pool, tenant_id.as_uuid())
            .await
            .map_err(map_tx_err)?;
        let handoff_id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.nursing_handoffs
                (tenant_id, encounter_id, author_id, shift_hours, summary_json)
             VALUES ($1, $2, $3, $4, $5)
             RETURNING handoff_id",
        )
        .bind(tenant_id.as_uuid())
        .bind(encounter_id)
        .bind(author_id)
        .bind(i32::from(handoff.shift_hours))
        .bind(summary_json)
        .fetch_one(tx.as_mut())
        .await
        .map_err(|_| ChartingDomainError::PersistenceUnavailable)?;
        tx.commit().await.map_err(map_tx_err)?;
        Ok(handoff_id)
    }
}

#[async_trait::async_trait]
impl WardShiftRepository for PgWardShiftRepository {
    async fn find_active_shift(
        &self,
        tenant_id: TenantId,
        ward_id: &WardId,
    ) -> Result<Option<ShiftWindow>, ChartingDomainError> {
        let mut tx = TenantTx::begin(&self.pool, tenant_id.as_uuid())
            .await
            .map_err(map_tx_err)?;

        let row: Option<ActiveShiftRow> = sqlx::query_as(
            "SELECT sa.signed_in_at, sa.shift_duration_seconds
             FROM public.shift_assignments sa
             JOIN public.wards w ON w.ward_id = sa.ward_id
             WHERE sa.tenant_id = $1
               AND w.ward_code = $2
               AND sa.signed_out_at IS NULL
               AND sa.shift_ends_at > now()
             ORDER BY sa.signed_in_at DESC
             LIMIT 1",
        )
        .bind(tenant_id.as_uuid())
        .bind(ward_id.as_str())
        .fetch_optional(tx.as_mut())
        .await
        .map_err(|_| ChartingDomainError::PersistenceUnavailable)?;

        tx.commit().await.map_err(map_tx_err)?;

        Ok(row.map(|r| ShiftWindow {
            tenant_id,
            ward_id: ward_id.clone(),
            started_at: r.signed_in_at,
            ends_at: r.signed_in_at + Duration::seconds(i64::from(r.shift_duration_seconds)),
        }))
    }
}

#[cfg(test)]
mod tests {
    use sqlx::postgres::PgPoolOptions;
    use uuid::Uuid;

    use super::PgWardShiftRepository;
    use crate::domain::ChartingDomainError;

    #[tokio::test]
    async fn pg_charting_repo_rejects_nil_tenant_before_touching_pool() {
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://u:p@127.0.0.1:1/db")
            .expect("lazy pool");
        let repo = PgWardShiftRepository::new(pool);
        let err = repo.find_active_shift_raw(Uuid::nil(), "ms-1").await;
        assert!(matches!(
            err,
            Err(ChartingDomainError::InvalidTenantContext)
        ));
    }
}
