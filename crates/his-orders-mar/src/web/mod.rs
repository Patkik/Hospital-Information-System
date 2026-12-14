//! Axum 0.8 HTTP handlers and router definitions for `his-orders-mar`.

use anyhow::Context;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    domain::{
        DoubleScanVerification, EpcsPrescribeCheck, LabSpecimenStatus, OrderDepartment, OrderId,
        OrdersMarDomainError, OrdersMarRepository, SepsisOpaAssessment, SepsisOpaResult, TenantId,
    },
    infrastructure::pg_repo::{MarAdministrationWrite, PgOrdersMarRepository},
};

const TENANT_HEADER: &str = "x-tenant-id";

/// Application-boundary error wrapper mapped to structured JSON responses.
#[derive(Debug)]
pub struct AppError(pub anyhow::Error);

impl From<anyhow::Error> for AppError {
    fn from(err: anyhow::Error) -> Self {
        Self(err)
    }
}

#[derive(Debug, Serialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    code: &'static str,
    message: &'static str,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, message) = if let Some(domain_err) =
            self.0.downcast_ref::<OrdersMarDomainError>()
        {
            match domain_err {
                OrdersMarDomainError::InvalidTenantContext => (
                    StatusCode::BAD_REQUEST,
                    "INVALID_TENANT_CONTEXT",
                    "A valid non-nil x-tenant-id header is required.",
                ),
                OrdersMarDomainError::InvalidOrderId => (
                    StatusCode::BAD_REQUEST,
                    "INVALID_ORDER_ID",
                    "Order ID must be a valid non-nil UUID.",
                ),
                OrdersMarDomainError::PatientWristbandMismatch => (
                    StatusCode::CONFLICT,
                    "PATIENT_WRISTBAND_MISMATCH",
                    "Scanned wristband does not match the target patient.",
                ),
                OrdersMarDomainError::MedicationBarcodeMismatch => (
                    StatusCode::CONFLICT,
                    "MEDICATION_BARCODE_MISMATCH",
                    "Scanned medication barcode does not match the active order.",
                ),
                OrdersMarDomainError::InvalidLabStateTransition => (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "INVALID_LAB_STATE_TRANSITION",
                    "Lab specimen cannot skip lifecycle stages.",
                ),
                OrdersMarDomainError::EpcsPushMfaRequired => (
                    StatusCode::FORBIDDEN,
                    "EPCS_PUSH_MFA_REQUIRED",
                    "EPCS controlled substance orders require verified push MFA.",
                ),
                OrdersMarDomainError::InvalidDrugCost | OrdersMarDomainError::DrugCostOverflow => (
                    StatusCode::BAD_REQUEST,
                    "INVALID_DRUG_COST",
                    "Invalid drug cost value in MAR rollup.",
                ),
                OrdersMarDomainError::InvalidIdempotencyKey => (
                    StatusCode::BAD_REQUEST,
                    "INVALID_IDEMPOTENCY_KEY",
                    "MAR administration requires a valid non-nil UUID idempotency_key.",
                ),
                OrdersMarDomainError::IdempotencyConflict => (
                    StatusCode::CONFLICT,
                    "IDEMPOTENCY_CONFLICT",
                    "Idempotency key already consumed by a different MAR order or encounter.",
                ),
                OrdersMarDomainError::PersistenceUnavailable => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "PERSISTENCE_UNAVAILABLE",
                    "Orders/MAR store is not yet connected.",
                ),
            }
        } else {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL_ERROR",
                "An unexpected internal error occurred.",
            )
        };

        (
            status,
            Json(ErrorEnvelope {
                error: ErrorBody { code, message },
            }),
        )
            .into_response()
    }
}

#[derive(Debug, Serialize)]
struct ModuleHealth {
    module: &'static str,
    status: &'static str,
}

#[derive(Debug, Serialize)]
struct OrderPreview {
    module: &'static str,
    tenant_id: TenantId,
    order_id: OrderId,
}

#[derive(Debug, Deserialize)]
struct DoubleScanPayload {
    expected_patient_token: String,
    scanned_wristband_token: String,
    expected_medication_ndc: String,
    scanned_medication_ndc: String,
}

#[derive(Debug, Serialize)]
struct DoubleScanResult {
    order_id: OrderId,
    mar_unlocked: bool,
}

/// Builds the nested Axum 0.8 router for `his-orders-mar` without a live database pool.
pub fn router() -> Router {
    router_with_pool(None)
}

/// Builds the nested Axum 0.8 router for `his-orders-mar` with optional `TenantTx` PostgreSQL pool.
pub fn router_with_pool(pool: Option<PgPool>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/orders", post(create_order))
        .route("/orders/{id}", get(get_order))
        .route("/orders/{id}/mar/double-scan", post(verify_mar_double_scan))
        .route("/orders/{id}/mar/administer", post(administer_mar_dose))
        .route(
            "/orders/{id}/specimen-transition",
            post(transition_specimen),
        )
        .route("/patients/{id}/sepsis-opa", post(evaluate_sepsis_opa))
        .with_state(pool)
}

async fn health() -> Json<ModuleHealth> {
    Json(ModuleHealth {
        module: "his-orders-mar",
        status: "ready",
    })
}

async fn get_order(
    State(pool): State<Option<PgPool>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<OrderPreview>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for clinical order")?;
    let order_id = OrderId::parse(&id).context("failed to parse order UUID path parameter")?;

    if let Some(pg_pool) = pool {
        let _exists = PgOrdersMarRepository::new(pg_pool)
            .order_exists(tenant_id, order_id)
            .await
            .context("failed to verify order existence via TenantTx")?;
    }

    Ok(Json(OrderPreview {
        module: "his-orders-mar",
        tenant_id,
        order_id,
    }))
}

#[derive(Debug, Deserialize)]
struct MarAdministerPayload {
    expected_patient_token: String,
    scanned_wristband_token: String,
    expected_medication_ndc: String,
    scanned_medication_ndc: String,
    idempotency_key: Uuid,
    encounter_id: Uuid,
    administered_by: Uuid,
    unit_cost_cents: i64,
}

#[derive(Debug, Serialize)]
struct MarAdministerResponse {
    mar_id: Uuid,
    order_id: OrderId,
    deduplicated: bool,
}

async fn administer_mar_dose(
    State(pool): State<Option<PgPool>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<MarAdministerPayload>,
) -> Result<Json<MarAdministerResponse>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for MAR administration")?;
    let order_id = OrderId::parse(&id).context("failed to parse order UUID path parameter")?;

    DoubleScanVerification {
        expected_patient_token: payload.expected_patient_token,
        scanned_wristband_token: payload.scanned_wristband_token,
        expected_medication_ndc: payload.expected_medication_ndc,
        scanned_medication_ndc: payload.scanned_medication_ndc,
    }
    .verify()
    .context("bedside MAR double-scan failed")?;

    let pg_pool = pool.ok_or_else(|| {
        anyhow::Error::new(OrdersMarDomainError::PersistenceUnavailable)
            .context("MAR dose administration requires PostgreSQL TenantTx connection pool")
    })?;
    let receipt = PgOrdersMarRepository::new(pg_pool)
        .record_mar_administration(
            tenant_id.as_uuid(),
            payload.idempotency_key,
            &MarAdministrationWrite {
                order_id: order_id.as_uuid(),
                encounter_id: payload.encounter_id,
                administered_by: payload.administered_by,
                unit_cost_cents: payload.unit_cost_cents,
            },
        )
        .await
        .context("idempotent MAR write failed")?;

    Ok(Json(MarAdministerResponse {
        mar_id: receipt.mar_id,
        order_id,
        deduplicated: receipt.deduplicated,
    }))
}

async fn verify_mar_double_scan(
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<DoubleScanPayload>,
) -> Result<Json<DoubleScanResult>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let _tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for MAR double-scan")?;
    let order_id = OrderId::parse(&id).context("failed to parse order UUID path parameter")?;

    DoubleScanVerification {
        expected_patient_token: payload.expected_patient_token,
        scanned_wristband_token: payload.scanned_wristband_token,
        expected_medication_ndc: payload.expected_medication_ndc,
        scanned_medication_ndc: payload.scanned_medication_ndc,
    }
    .verify()
    .context("bedside MAR double-scan failed")?;

    Ok(Json(DoubleScanResult {
        order_id,
        mar_unlocked: true,
    }))
}

#[derive(Debug, Deserialize)]
struct CreateOrderPayload {
    department: OrderDepartment,
    catalog_code: String,
    is_controlled: bool,
    has_dea_number: Option<bool>,
    push_mfa_verified: Option<bool>,
    encounter_id: Option<Uuid>,
    ordered_by: Option<Uuid>,
}

#[derive(Debug, Serialize)]
struct CreatedOrderResponse {
    order_id: String,
    department: OrderDepartment,
    catalog_code: String,
    status: &'static str,
    epcs_disposition: Option<crate::domain::EpcsDisposition>,
}

async fn create_order(
    State(pool): State<Option<PgPool>>,
    headers: HeaderMap,
    Json(payload): Json<CreateOrderPayload>,
) -> Result<Json<CreatedOrderResponse>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for order placement")?;

    let epcs_disposition = if payload.is_controlled {
        Some(
            EpcsPrescribeCheck {
                has_dea_number: payload.has_dea_number.unwrap_or(false),
                push_mfa_verified: payload.push_mfa_verified.unwrap_or(false),
            }
            .evaluate()
            .context("EPCS controlled substance verification failed")?,
        )
    } else {
        None
    };

    let order_uuid = Uuid::new_v4();
    if let Some(pg_pool) = pool {
        let encounter_id = payload.encounter_id.unwrap_or_else(Uuid::new_v4);
        let ordered_by = payload.ordered_by.unwrap_or_else(Uuid::new_v4);
        PgOrdersMarRepository::new(pg_pool)
            .insert_order(
                tenant_id,
                order_uuid,
                encounter_id,
                payload.department,
                &payload.catalog_code,
                ordered_by,
            )
            .await
            .context("failed to persist clinical order via TenantTx")?;
    }

    Ok(Json(CreatedOrderResponse {
        order_id: order_uuid.to_string(),
        department: payload.department,
        catalog_code: payload.catalog_code,
        status: "ROUTED",
        epcs_disposition,
    }))
}

#[derive(Debug, Deserialize)]
struct SpecimenTransitionPayload {
    current: LabSpecimenStatus,
    next: LabSpecimenStatus,
}

#[derive(Debug, Serialize)]
struct SpecimenTransitionResponse {
    order_id: OrderId,
    stage: LabSpecimenStatus,
}

async fn transition_specimen(
    State(pool): State<Option<PgPool>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<SpecimenTransitionPayload>,
) -> Result<Json<SpecimenTransitionResponse>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for specimen transition")?;
    let order_id = OrderId::parse(&id).context("failed to parse order UUID path parameter")?;
    let stage = if let Some(pg_pool) = pool {
        PgOrdersMarRepository::new(pg_pool)
            .advance_specimen_stage(tenant_id, order_id, payload.current, payload.next)
            .await
            .context("persisted specimen lifecycle transition failed")?
    } else {
        payload
            .current
            .advance(payload.next)
            .context("invalid lab specimen lifecycle transition")?
    };

    Ok(Json(SpecimenTransitionResponse { order_id, stage }))
}

#[derive(Debug, Deserialize)]
struct SepsisOpaPayload {
    lactate_mmol_x10: u16,
    temp_c_x10: u16,
    hr_bpm: u16,
    sbp_mmhg: u16,
    wbc_x10: u16,
}

async fn evaluate_sepsis_opa(
    headers: HeaderMap,
    Path(_id): Path<String>,
    Json(payload): Json<SepsisOpaPayload>,
) -> Result<Json<SepsisOpaResult>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let _tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for sepsis OPA evaluation")?;

    Ok(Json(SepsisOpaAssessment::evaluate(
        payload.lactate_mmol_x10,
        payload.temp_c_x10,
        payload.hr_bpm,
        payload.sbp_mmhg,
        payload.wbc_x10,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http::{Method, Request, header};
    use tower::ServiceExt;

    #[tokio::test]
    async fn order_route_rejects_invalid_uuid() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/orders/not-a-uuid")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn order_route_accepts_valid_tenant_and_order_id() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/orders/22222222-2222-4222-8222-222222222222")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn mar_double_scan_keeps_fields_locked_on_mismatch() {
        let mismatch = router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/orders/22222222-2222-4222-8222-222222222222/mar/double-scan")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"expected_patient_token":"W1","scanned_wristband_token":"W2","expected_medication_ndc":"N1","scanned_medication_ndc":"N1"}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(mismatch.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn specimen_transition_and_sepsis_opa_routes_enforce_lifecycle() {
        let skipped = router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/orders/22222222-2222-4222-8222-222222222222/specimen-transition")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"current":"OrderPlaced","next":"Resulted"}"#))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(skipped.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let sepsis = router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/patients/mrn-1001/sepsis-opa")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"lactate_mmol_x10":28,"temp_c_x10":389,"hr_bpm":114,"sbp_mmhg":88,"wbc_x10":162}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(sepsis.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn mar_administer_route_fails_closed_without_pg_pool_after_double_scan() {
        let missing_db = router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/orders/22222222-2222-4222-8222-222222222222/mar/administer")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"expected_patient_token":"W1","scanned_wristband_token":"W1","expected_medication_ndc":"N1","scanned_medication_ndc":"N1","idempotency_key":"33333333-3333-4333-8333-333333333333","encounter_id":"44444444-4444-4444-8444-444444444444","administered_by":"55555555-5555-4555-8555-555555555555","unit_cost_cents":15000}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(missing_db.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}
