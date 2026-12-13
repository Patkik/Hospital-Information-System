//! Axum 0.8 HTTP handlers and router definitions for `his-orders-mar`.

use anyhow::Context;
use axum::{
    Json, Router,
    extract::Path,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

use crate::domain::{DoubleScanVerification, OrderId, OrdersMarDomainError, TenantId};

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

/// Builds the nested Axum 0.8 router for `his-orders-mar` (`/api/v1/orders-mar/...`).
pub fn router() -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/orders/{id}", get(get_order))
        .route("/orders/{id}/mar/double-scan", post(verify_mar_double_scan))
}

async fn health() -> Json<ModuleHealth> {
    Json(ModuleHealth {
        module: "his-orders-mar",
        status: "ready_for_scaffolding",
    })
}

async fn get_order(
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

    Ok(Json(OrderPreview {
        module: "his-orders-mar",
        tenant_id,
        order_id,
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
}
