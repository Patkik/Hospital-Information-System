//! Axum 0.8 HTTP handlers and router definitions for `his-inventory`.

use anyhow::Context;
use axum::{
    Json, Router,
    extract::Path,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;

use crate::domain::{InventoryDomainError, InventoryItemId, TenantId};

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
            if let Some(domain_err) = self.0.downcast_ref::<InventoryDomainError>() {
                match domain_err {
                    InventoryDomainError::InvalidTenantContext => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_TENANT_CONTEXT",
                        "A valid non-nil x-tenant-id header is required.",
                    ),
                    InventoryDomainError::InvalidItemId => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_ITEM_ID",
                        "Inventory item ID must be a valid non-nil UUID.",
                    ),
                    InventoryDomainError::InvalidRoomScan => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_ROOM_SCAN",
                        "Room ID and at least one QR/chip asset tag are required.",
                    ),
                    InventoryDomainError::PartitionViolation => (
                        StatusCode::CONFLICT,
                        "PARTITION_VIOLATION",
                        "Pharmacy and medical device inventories are strictly segregated.",
                    ),
                    InventoryDomainError::PersistenceUnavailable => (
                        StatusCode::SERVICE_UNAVAILABLE,
                        "PERSISTENCE_UNAVAILABLE",
                        "Inventory store is not yet connected.",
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
struct InventoryItemPreview {
    module: &'static str,
    tenant_id: TenantId,
    item_id: InventoryItemId,
}

/// Builds the nested Axum 0.8 router for `his-inventory` (`/api/v1/inventory/...`).
pub fn router() -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/items/{id}", get(get_item))
}

async fn health() -> Json<ModuleHealth> {
    Json(ModuleHealth {
        module: "his-inventory",
        status: "ready_for_scaffolding",
    })
}

async fn get_item(
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<InventoryItemPreview>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for inventory lookup")?;
    let item_id =
        InventoryItemId::parse(&id).context("failed to parse inventory item path parameter")?;

    Ok(Json(InventoryItemPreview {
        module: "his-inventory",
        tenant_id,
        item_id,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http::Request;
    use tower::ServiceExt;

    #[tokio::test]
    async fn item_route_fails_closed_without_tenant() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/items/33333333-3333-4333-8333-333333333333")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn item_route_accepts_valid_tenant_and_item_id() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/items/33333333-3333-4333-8333-333333333333")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
    }
}
