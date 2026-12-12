//! Axum 0.8 HTTP handlers and router definitions for `his-charting`.

use anyhow::Context;
use axum::{
    Json, Router,
    extract::Path,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;

use crate::domain::{ChartingDomainError, TenantId, WardId};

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
            if let Some(domain_err) = self.0.downcast_ref::<ChartingDomainError>() {
                match domain_err {
                    ChartingDomainError::InvalidTenantContext => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_TENANT_CONTEXT",
                        "A valid non-nil x-tenant-id header is required.",
                    ),
                    ChartingDomainError::InvalidWardId => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_WARD_ID",
                        "Ward identifier must be lowercase alphanumeric/hyphen/underscore.",
                    ),
                    ChartingDomainError::ShiftInactive => (
                        StatusCode::FORBIDDEN,
                        "SHIFT_INACTIVE",
                        "Active 8-hour ward shift assignment is required.",
                    ),
                    ChartingDomainError::PersistenceUnavailable => (
                        StatusCode::SERVICE_UNAVAILABLE,
                        "PERSISTENCE_UNAVAILABLE",
                        "Charting store is not yet connected.",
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
struct WardRosterPreview {
    module: &'static str,
    tenant_id: TenantId,
    ward_id: WardId,
}

/// Builds the nested Axum 0.8 router for `his-charting` (`/api/v1/charting/...`).
pub fn router() -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/wards/{id}", get(get_ward_roster))
}

async fn health() -> Json<ModuleHealth> {
    Json(ModuleHealth {
        module: "his-charting",
        status: "ready_for_scaffolding",
    })
}

async fn get_ward_roster(
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<WardRosterPreview>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id =
        TenantId::parse(raw_tenant).context("failed to extract tenant context for ward roster")?;
    let ward_id = WardId::parse(&id).context("failed to validate ward path parameter")?;

    Ok(Json(WardRosterPreview {
        module: "his-charting",
        tenant_id,
        ward_id,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http::Request;
    use tower::ServiceExt;

    #[tokio::test]
    async fn ward_route_rejects_missing_tenant_header() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/wards/icu-1")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn ward_route_resolves_with_valid_tenant() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/wards/icu-1")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
    }
}
