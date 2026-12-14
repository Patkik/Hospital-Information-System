//! Axum 0.8 HTTP handlers and router definitions for `his-charting`.

use anyhow::Context;
use axum::{
    Json, Router,
    extract::Path,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

use crate::domain::{
    AuditedNursingHandoff, ChartingDomainError, DischargeMedRec, DischargeMedRecItem,
    DischargeMedRecReceipt, FlowsheetMacroSubmission, ShiftTransitionIntent, TenantId, WardId,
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
                        "Active ward shift assignment is required.",
                    ),
                    ChartingDomainError::MacroLineVerificationRequired => (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "MACRO_LINE_VERIFICATION_REQUIRED",
                        "Every Flowsheet Macro line must be verified by the clinician before save.",
                    ),
                    ChartingDomainError::IncompleteCf4Summary
                    | ChartingDomainError::Cf4BloodPressureRequired => (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "INVALID_CF4_SUMMARY",
                        "CF4 clinical summary failed validation checks.",
                    ),
                    ChartingDomainError::IncompleteMedRec => (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "INCOMPLETE_MED_REC",
                        "Every home medication must be reconciled before discharge.",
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

#[derive(Debug, Serialize)]
struct ShiftSignOutResponse {
    ward_id: WardId,
    intent: ShiftTransitionIntent,
    consistency: &'static str,
}

#[derive(Debug, Deserialize)]
struct MacroSaveRequest {
    submission: FlowsheetMacroSubmission,
}

#[derive(Debug, Serialize)]
struct MacroSaveResponse {
    chart_id: String,
    verified_lines: usize,
}

/// Builds the nested Axum 0.8 router for `his-charting` (`/api/v1/charting/...`).
pub fn router() -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/wards/{id}", get(get_ward_roster))
        .route("/wards/{id}/shifts/sign-out", post(sign_out_shift))
        .route("/charts/{id}/flowsheets/macros", post(save_flowsheet_macro))
        .route("/charts/{id}/handoff", post(commit_nursing_handoff))
        .route(
            "/charts/{id}/discharge-medrec",
            post(finalize_discharge_medrec),
        )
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

async fn sign_out_shift(
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<ShiftSignOutResponse>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let _tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for shift sign-out")?;
    let ward_id = WardId::parse(&id).context("failed to validate ward path parameter")?;

    Ok(Json(ShiftSignOutResponse {
        ward_id,
        intent: ShiftTransitionIntent::SignOut {
            require_higher_consistency: true,
        },
        consistency: "HIGHER_CONSISTENCY",
    }))
}

async fn save_flowsheet_macro(
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<MacroSaveRequest>,
) -> Result<Json<MacroSaveResponse>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let _tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for flowsheet macro")?;
    payload
        .submission
        .validate()
        .context("flowsheet macro line-by-line verification failed")?;

    Ok(Json(MacroSaveResponse {
        chart_id: id,
        verified_lines: payload.submission.lines.len(),
    }))
}

#[derive(Debug, Serialize)]
struct HandoffCommitResponse {
    chart_id: String,
    shift_hours: u8,
    audited: bool,
}

async fn commit_nursing_handoff(
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<AuditedNursingHandoff>,
) -> Result<Json<HandoffCommitResponse>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let _tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for nursing handoff")?;

    Ok(Json(HandoffCommitResponse {
        chart_id: id,
        shift_hours: payload.shift_hours,
        audited: true,
    }))
}

#[derive(Debug, Deserialize)]
struct DischargeMedRecRequest {
    items: Vec<DischargeMedRecItem>,
}

async fn finalize_discharge_medrec(
    headers: HeaderMap,
    Path(_id): Path<String>,
    Json(payload): Json<DischargeMedRecRequest>,
) -> Result<Json<DischargeMedRecReceipt>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let _tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for discharge MedRec")?;
    let receipt =
        DischargeMedRec::finalize(&payload.items).context("discharge MedRec validation failed")?;
    Ok(Json(receipt))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http::{Method, Request, header};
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

    #[tokio::test]
    async fn macro_route_rejects_unverified_line_and_accepts_verified() {
        let unverified = router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/charts/mrn-1001/flowsheets/macros")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"submission":{"interval":"Hr4","lines":[{"field":"Pain","value":"0/10","clinician_verified":false}]}}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(unverified.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let verified = router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/charts/mrn-1001/flowsheets/macros")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"submission":{"interval":"Hr4","lines":[{"field":"Pain","value":"0/10","clinician_verified":true}]}}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(verified.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn discharge_medrec_route_blocks_pending_meds() {
        let resp = router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/charts/mrn-1001/discharge-medrec")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"items":[{"medication_name":"Metformin 500mg","is_inpatient_iv":false,"disposition":"Pending"}]}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}
