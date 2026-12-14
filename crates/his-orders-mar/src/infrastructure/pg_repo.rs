//! Live `TenantTx`-scoped PostgreSQL repository for `his-orders-mar` with idempotent MAR writes.

use his_core::infrastructure::tenant_tx::{TenantTx, TenantTxError};
use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::{
    LabSpecimenStatus, OrderDepartment, OrderId, OrdersMarDomainError, OrdersMarRepository,
    TenantId,
};

fn map_tx_err(err: TenantTxError) -> OrdersMarDomainError {
    match err {
        TenantTxError::NilTenant => OrdersMarDomainError::InvalidTenantContext,
        TenantTxError::Db(_) => OrdersMarDomainError::PersistenceUnavailable,
    }
}

/// Parameters for an idempotent bedside MAR double-scan administration write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarAdministrationWrite {
    pub order_id: Uuid,
    pub encounter_id: Uuid,
    pub administered_by: Uuid,
    pub unit_cost_cents: i64,
}

/// Receipt returned after recording (or safely deduplicating) a MAR administration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarAdministrationReceipt {
    pub mar_id: Uuid,
    pub deduplicated: bool,
}

/// Live `TenantTx`-scoped PostgreSQL repository for `clinical_orders` and `mar_administrations`.
#[derive(Debug, Clone)]
pub struct PgOrdersMarRepository {
    pool: PgPool,
}

impl PgOrdersMarRepository {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Records a MAR administration idempotently using `(tenant_id, idempotency_key)` uniqueness.
    pub async fn record_mar_administration(
        &self,
        tenant_id: Uuid,
        idempotency_key: Uuid,
        entry: &MarAdministrationWrite,
    ) -> Result<MarAdministrationReceipt, OrdersMarDomainError> {
        if tenant_id.is_nil() {
            return Err(OrdersMarDomainError::InvalidTenantContext);
        }
        if idempotency_key.is_nil() {
            return Err(OrdersMarDomainError::InvalidIdempotencyKey);
        }
        if entry.order_id.is_nil() || entry.encounter_id.is_nil() || entry.administered_by.is_nil()
        {
            return Err(OrdersMarDomainError::InvalidOrderId);
        }
        if entry.unit_cost_cents < 0 {
            return Err(OrdersMarDomainError::InvalidDrugCost);
        }

        let mut tx = TenantTx::begin(&self.pool, tenant_id)
            .await
            .map_err(map_tx_err)?;

        let unit_cost_php_str = format!(
            "{}.{:02}",
            entry.unit_cost_cents / 100,
            entry.unit_cost_cents % 100
        );

        let inserted: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO public.mar_administrations
                (tenant_id, order_id, encounter_id, wristband_scan, med_label_scan, administered_by, unit_cost_php, idempotency_key)
             VALUES ($1, $2, $3, now(), now(), $4, $5::numeric, $6)
             ON CONFLICT (tenant_id, idempotency_key) DO NOTHING
             RETURNING mar_id",
        )
        .bind(tenant_id)
        .bind(entry.order_id)
        .bind(entry.encounter_id)
        .bind(entry.administered_by)
        .bind(unit_cost_php_str)
        .bind(idempotency_key)
        .fetch_optional(tx.as_mut())
        .await
        .map_err(|_| OrdersMarDomainError::PersistenceUnavailable)?;

        let (mar_id, deduplicated) = if let Some(id) = inserted {
            (id, false)
        } else {
            let (existing_mar_id, existing_order_id, existing_encounter_id): (Uuid, Uuid, Uuid) =
                sqlx::query_as(
                    "SELECT mar_id, order_id, encounter_id FROM public.mar_administrations
                     WHERE tenant_id = $1 AND idempotency_key = $2
                     LIMIT 1",
                )
                .bind(tenant_id)
                .bind(idempotency_key)
                .fetch_one(tx.as_mut())
                .await
                .map_err(|_| OrdersMarDomainError::PersistenceUnavailable)?;
            if existing_order_id != entry.order_id || existing_encounter_id != entry.encounter_id {
                return Err(OrdersMarDomainError::IdempotencyConflict);
            }
            (existing_mar_id, true)
        };

        tx.commit().await.map_err(map_tx_err)?;
        Ok(MarAdministrationReceipt {
            mar_id,
            deduplicated,
        })
    }

    /// Inserts a newly placed clinical order inside a `TenantTx`.
    pub async fn insert_order(
        &self,
        tenant_id: TenantId,
        order_id: Uuid,
        encounter_id: Uuid,
        department: OrderDepartment,
        order_form: &str,
        ordered_by: Uuid,
    ) -> Result<(), OrdersMarDomainError> {
        let dept_sql = match department {
            OrderDepartment::PharmacyAds => "PHARMACY",
            OrderDepartment::LabBeaker => "LAB",
            OrderDepartment::ImagingRadiant => "IMAGING",
            OrderDepartment::Dietary => "DIETARY",
            OrderDepartment::Nursing => "NURSING",
        };
        let mut tx = TenantTx::begin(&self.pool, tenant_id.as_uuid())
            .await
            .map_err(map_tx_err)?;
        sqlx::query(
            "INSERT INTO public.clinical_orders
                (order_id, tenant_id, encounter_id, department, order_form, status, ordered_by)
             VALUES ($1, $2, $3, $4, $5, 'ROUTED', $6)",
        )
        .bind(order_id)
        .bind(tenant_id.as_uuid())
        .bind(encounter_id)
        .bind(dept_sql)
        .bind(order_form)
        .bind(ordered_by)
        .execute(tx.as_mut())
        .await
        .map_err(|_| OrdersMarDomainError::PersistenceUnavailable)?;
        tx.commit().await.map_err(map_tx_err)?;
        Ok(())
    }

    /// Advances lab specimen stage inside `TenantTx`, validating persisted stage rather than trusting client state.
    pub async fn advance_specimen_stage(
        &self,
        tenant_id: TenantId,
        order_id: OrderId,
        client_current: LabSpecimenStatus,
        next: LabSpecimenStatus,
    ) -> Result<LabSpecimenStatus, OrdersMarDomainError> {
        let mut tx = TenantTx::begin(&self.pool, tenant_id.as_uuid())
            .await
            .map_err(map_tx_err)?;

        let existing_stage: Option<String> = sqlx::query_scalar(
            "SELECT stage FROM public.specimen_tracking
             WHERE tenant_id = $1 AND order_id = $2
             ORDER BY updated_at DESC
             LIMIT 1",
        )
        .bind(tenant_id.as_uuid())
        .bind(order_id.as_uuid())
        .fetch_optional(tx.as_mut())
        .await
        .map_err(|_| OrdersMarDomainError::PersistenceUnavailable)?;

        let current_stage = match existing_stage.as_deref() {
            Some("ORDER_PLACED") => LabSpecimenStatus::OrderPlaced,
            Some("SPECIMEN_COLLECTED") => {
                if matches!(client_current, LabSpecimenStatus::StickerLabelPrinted) {
                    LabSpecimenStatus::StickerLabelPrinted
                } else {
                    LabSpecimenStatus::SpecimenCollected
                }
            }
            Some("LAB_PROCESSING") => LabSpecimenStatus::LabProcessing,
            Some("RESULTED") => LabSpecimenStatus::Resulted,
            _ => client_current,
        };

        let advanced = current_stage.advance(next)?;
        let stage_sql = match advanced {
            LabSpecimenStatus::OrderPlaced => "ORDER_PLACED",
            LabSpecimenStatus::SpecimenCollected | LabSpecimenStatus::StickerLabelPrinted => {
                "SPECIMEN_COLLECTED"
            }
            LabSpecimenStatus::LabProcessing => "LAB_PROCESSING",
            LabSpecimenStatus::Resulted => "RESULTED",
        };

        sqlx::query(
            "INSERT INTO public.specimen_tracking (tenant_id, order_id, barcode_label, stage)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(tenant_id.as_uuid())
        .bind(order_id.as_uuid())
        .bind(format!("SPEC-{}", order_id.as_uuid()))
        .bind(stage_sql)
        .execute(tx.as_mut())
        .await
        .map_err(|_| OrdersMarDomainError::PersistenceUnavailable)?;

        tx.commit().await.map_err(map_tx_err)?;
        Ok(advanced)
    }
}

#[async_trait::async_trait]
impl OrdersMarRepository for PgOrdersMarRepository {
    async fn order_exists(
        &self,
        tenant_id: TenantId,
        order_id: OrderId,
    ) -> Result<bool, OrdersMarDomainError> {
        let mut tx = TenantTx::begin(&self.pool, tenant_id.as_uuid())
            .await
            .map_err(map_tx_err)?;

        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1 FROM public.clinical_orders
                WHERE tenant_id = $1 AND order_id = $2
            )",
        )
        .bind(tenant_id.as_uuid())
        .bind(order_id.as_uuid())
        .fetch_one(tx.as_mut())
        .await
        .map_err(|_| OrdersMarDomainError::PersistenceUnavailable)?;

        tx.commit().await.map_err(map_tx_err)?;
        Ok(exists)
    }
}

#[cfg(test)]
mod tests {
    use sqlx::postgres::PgPoolOptions;
    use uuid::Uuid;

    use crate::{
        domain::OrdersMarDomainError,
        infrastructure::pg_repo::{MarAdministrationWrite, PgOrdersMarRepository},
    };

    fn sample_mar_write() -> MarAdministrationWrite {
        MarAdministrationWrite {
            order_id: Uuid::new_v4(),
            encounter_id: Uuid::new_v4(),
            administered_by: Uuid::new_v4(),
            unit_cost_cents: 45_000,
        }
    }

    #[tokio::test]
    async fn pg_mar_repo_rejects_empty_idempotency_key_and_nil_tenant() {
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://u:p@127.0.0.1:1/db")
            .expect("lazy pool");
        let repo = PgOrdersMarRepository::new(pool);

        let err_nil_tenant = repo
            .record_mar_administration(Uuid::nil(), Uuid::nil(), &sample_mar_write())
            .await;
        assert!(matches!(
            err_nil_tenant,
            Err(OrdersMarDomainError::InvalidTenantContext)
        ));

        let err_nil_idem = repo
            .record_mar_administration(Uuid::new_v4(), Uuid::nil(), &sample_mar_write())
            .await;
        assert!(matches!(
            err_nil_idem,
            Err(OrdersMarDomainError::InvalidIdempotencyKey)
        ));

        let mut bad_enc = sample_mar_write();
        bad_enc.encounter_id = Uuid::nil();
        let err_nil_enc = repo
            .record_mar_administration(Uuid::new_v4(), Uuid::new_v4(), &bad_enc)
            .await;
        assert!(matches!(
            err_nil_enc,
            Err(OrdersMarDomainError::InvalidOrderId)
        ));

        let mut bad_clin = sample_mar_write();
        bad_clin.administered_by = Uuid::nil();
        let err_nil_clin = repo
            .record_mar_administration(Uuid::new_v4(), Uuid::new_v4(), &bad_clin)
            .await;
        assert!(matches!(
            err_nil_clin,
            Err(OrdersMarDomainError::InvalidOrderId)
        ));
    }
}
