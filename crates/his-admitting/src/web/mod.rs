//! Axum 0.8 HTTP handlers and router definitions for `his-admitting`.

use anyhow::Context;
use axum::{
    Json, Router,
    extract::Path,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::NaiveDate;
use his_admin::domain::RolloutState;
use his_core::domain::philhealth::{PhilHealthPen, PhilHealthPin};
use serde::{Deserialize, Serialize};

use crate::domain::{
    AdmittingDomainError, EcewsEligibilityRequest, EcewsEligibilityResult, Mrn, TenantId,
    ThreePlusOneVerification, evaluate_ecews_staged_mock,
};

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
                    AdmittingDomainError::ThreePlusOneMismatch => (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "THREE_PLUS_ONE_MISMATCH",
                        "3+1 patient verification failed (Name, Legal Sex, DOB, and MRN required).",
                    ),
                    AdmittingDomainError::InvalidPhilHealthIdentifier(_) => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_PHILHEALTH_IDENTIFIER",
                        "PhilHealth PIN/PEN must follow 12-digit 2-9-1 format (NN-NNNNNNNNN-N).",
                    ),
                    AdmittingDomainError::ExternalPhilHealthNotWired => (
                        StatusCode::SERVICE_UNAVAILABLE,
                        "PHILHEALTH_TRANSPORT_UNAVAILABLE",
                        "External PhilHealth PILOT/LIVE gateway is not enabled.",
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

#[derive(Debug, Deserialize)]
struct VerifyPatientRequest {
    expected_legal_name: String,
    expected_legal_sex: String,
    expected_dob: NaiveDate,
    provided_legal_name: String,
    provided_legal_sex: String,
    provided_dob: NaiveDate,
    provided_mrn: String,
}

#[derive(Debug, Serialize)]
struct VerifyPatientResponse {
    verified: bool,
    mrn: Mrn,
}

#[derive(Debug, Deserialize)]
struct EcewsRequestPayload {
    pin: String,
    employer_pen: Option<String>,
}

/// Builds the nested Axum 0.8 router for `his-admitting` (`/api/v1/admitting/...`).
pub fn router() -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/patients/{id}", get(get_patient_by_mrn))
        .route("/patients/{id}/verify", post(verify_patient_3plus1))
        .route("/patients/{id}/philhealth/ecews", post(check_ecews_staged))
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

async fn verify_patient_3plus1(
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<VerifyPatientRequest>,
) -> Result<Json<VerifyPatientResponse>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let _tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract fail-closed tenant context for 3+1 verification")?;
    let expected_mrn = Mrn::parse(&id).context("invalid expected MRN path parameter")?;
    let provided_mrn = Mrn::parse(&payload.provided_mrn).context("invalid provided MRN")?;

    let check = ThreePlusOneVerification {
        expected_legal_name: payload.expected_legal_name,
        expected_legal_sex: payload.expected_legal_sex,
        expected_dob: payload.expected_dob,
        expected_mrn: expected_mrn.clone(),
        provided_legal_name: payload.provided_legal_name,
        provided_legal_sex: payload.provided_legal_sex,
        provided_dob: payload.provided_dob,
        provided_mrn,
    };
    check.verify().context("3+1 patient safety gate failed")?;

    Ok(Json(VerifyPatientResponse {
        verified: true,
        mrn: expected_mrn,
    }))
}

async fn check_ecews_staged(
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<EcewsRequestPayload>,
) -> Result<Json<EcewsEligibilityResult>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let _tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract fail-closed tenant context for eCEWS")?;
    let _mrn = Mrn::parse(&id).context("invalid MRN path parameter for eCEWS")?;

    let pin = PhilHealthPin::parse(&payload.pin)
        .map_err(AdmittingDomainError::from)
        .context("invalid PhilHealth PIN")?;
    let employer_pen = payload
        .employer_pen
        .as_deref()
        .map(|raw| PhilHealthPen::parse(raw).map_err(AdmittingDomainError::from))
        .transpose()
        .context("invalid PhilHealth Employer PEN")?;

    let result = evaluate_ecews_staged_mock(&EcewsEligibilityRequest {
        pin,
        employer_pen,
        rollout_state: RolloutState::default(),
    })
    .context("failed to evaluate eCEWS under STAGED_MOCK")?;

    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http::{Method, Request, header};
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

    #[tokio::test]
    async fn ecews_endpoint_validates_2_9_1_pin_and_returns_staged_mock() {
        let bad_pin = router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/patients/MRN-10001/philhealth/ecews")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"pin":"123456"}"#))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(bad_pin.status(), StatusCode::BAD_REQUEST);

        let ok_pin = router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/patients/MRN-10001/philhealth/ecews")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"pin":"12-345678901-2"}"#))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(ok_pin.status(), StatusCode::OK);
    }
}
