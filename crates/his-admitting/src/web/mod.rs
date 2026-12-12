//! Axum 0.8 HTTP handlers and router definitions for `his-admitting`.

use anyhow::Context;
use axum::{
    Json, Router,
    extract::Path,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;

use crate::domain::{AdmittingDomainError, Mrn, TenantId};

const TENANT_HEADER: &str = "x-tenant-id";

/// Application-boundary error wrapper converting `anyhow::Error` into structured JSON responses.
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
            if let Some(domain_err) = self.0.downcast_ref::<AdmittingDomainError>() {
                match domain_err {
                    AdmittingDomainError::InvalidTenantContext => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_TENANT_CONTEXT",
                        "A valid non-nil x-tenant-id header is required.",
                    ),
                    AdmittingDomainError::InvalidMrnFormat => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_MRN",
                        "MRN must follow MRN-<4..20 alphanumerics>.",
                    ),
                    AdmittingDomainError::InvalidAccountNumber => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_ACCOUNT_NUMBER",
                        "Account number format is invalid.",
                    ),
                    AdmittingDomainError::ChartNotFound => (
                        StatusCode::NOT_FOUND,
                        "CHART_NOT_FOUND",
                        "Patient chart was not found.",
                    ),
                    AdmittingDomainError::PersistenceUnavailable => (
                        StatusCode::SERVICE_UNAVAILABLE,
                        "PERSISTENCE_UNAVAILABLE",
                        "Admitting store is not yet connected.",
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
struct PatientLookupPreview {
    module: &'static str,
    tenant_id: TenantId,
    mrn: Mrn,
    scaffold_status: &'static str,
}

/// Builds the nested Axum 0.8 router for `his-admitting` (`/api/v1/admitting/...`).
pub fn router() -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/patients/{id}", get(get_patient_by_mrn))
}

async fn health() -> Json<ModuleHealth> {
    Json(ModuleHealth {
        module: "his-admitting",
        status: "ready_for_scaffolding",
    })
}

async fn get_patient_by_mrn(
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<PatientLookupPreview>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract fail-closed tenant context for admitting lookup")?;
    let mrn = Mrn::parse(&id).context("failed to validate patient MRN path parameter")?;

    Ok(Json(PatientLookupPreview {
        module: "his-admitting",
        tenant_id,
        mrn,
        scaffold_status: "skeleton_verified",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http::Request;
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_endpoint_returns_ok() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn patient_route_fails_closed_without_tenant_header() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/patients/MRN-10001")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn patient_route_accepts_axum_08_brace_param_with_valid_tenant() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/patients/MRN-10001")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
    }
}
