//! Axum 0.8 HTTP handlers and router definitions for `his-billing`.

use anyhow::Context;
use axum::{
    Json, Router,
    extract::Path,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;

use crate::domain::{BillingAccountId, BillingDomainError, TenantId};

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
        let (status, code, message) =
            if let Some(domain_err) = self.0.downcast_ref::<BillingDomainError>() {
                match domain_err {
                    BillingDomainError::InvalidTenantContext => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_TENANT_CONTEXT",
                        "A valid non-nil x-tenant-id header is required.",
                    ),
                    BillingDomainError::InvalidAccountId => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_ACCOUNT_ID",
                        "Billing account ID must be a valid non-nil UUID.",
                    ),
                    BillingDomainError::NegativeChargeAmount => (
                        StatusCode::BAD_REQUEST,
                        "NEGATIVE_CHARGE_AMOUNT",
                        "Charge amounts must be non-negative integer cents.",
                    ),
                    BillingDomainError::LedgerOverflow => (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "LEDGER_OVERFLOW",
                        "Monetary calculation exceeded safe bounds.",
                    ),
                    BillingDomainError::InvalidDiagnosisPointer
                    | BillingDomainError::UnlinkedDiagnosisPointer => (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "INVALID_DIAGNOSIS_POINTER",
                        "Charge line requires valid ICD-10-CM diagnosis pointers (1..=12).",
                    ),
                    BillingDomainError::PersistenceUnavailable => (
                        StatusCode::SERVICE_UNAVAILABLE,
                        "PERSISTENCE_UNAVAILABLE",
                        "Billing store is not yet connected.",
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
struct BillingAccountPreview {
    module: &'static str,
    tenant_id: TenantId,
    account_id: BillingAccountId,
}

/// Builds the nested Axum 0.8 router for `his-billing` (`/api/v1/billing/...`).
pub fn router() -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/accounts/{id}", get(get_account_review))
}

async fn health() -> Json<ModuleHealth> {
    Json(ModuleHealth {
        module: "his-billing",
        status: "ready_for_scaffolding",
    })
}

async fn get_account_review(
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<BillingAccountPreview>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for billing account")?;
    let account_id =
        BillingAccountId::parse(&id).context("failed to parse billing account path parameter")?;

    Ok(Json(BillingAccountPreview {
        module: "his-billing",
        tenant_id,
        account_id,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http::Request;
    use tower::ServiceExt;

    #[tokio::test]
    async fn account_route_fails_closed_without_tenant() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/accounts/44444444-4444-4444-8444-444444444444")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn account_route_accepts_valid_tenant_and_account_id() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/accounts/44444444-4444-4444-8444-444444444444")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
    }
}
