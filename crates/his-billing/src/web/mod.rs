//! Axum 0.8 HTTP handlers and router definitions for `his-billing`.

use anyhow::Context;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::NaiveDate;
use his_admin::domain::RolloutState;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::{
    domain::{
        BillingAccountId, BillingAccountRepository, BillingDomainError, CaseRateBenefit,
        CaseRateCodeSystem, CaseRateRank, FilingSlaStatus, MoneyCents, TenantId,
        evaluate_philhealth_60_day_sla, validate_diagnosis_pointer_links,
    },
    infrastructure::pg_repo::PgBillingAccountRepository,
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
            self.0.downcast_ref::<BillingDomainError>()
        {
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
                | BillingDomainError::UnlinkedDiagnosisPointer
                | BillingDomainError::InvalidCptModifier => (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "INVALID_DIAGNOSIS_POINTER",
                    "Charge line requires valid ICD-10-CM diagnosis pointers (1..=12) and 2-char CPT modifier.",
                ),
                BillingDomainError::InvalidCaseRateSplit
                | BillingDomainError::FilingBeforeDischarge
                | BillingDomainError::InvalidEccsaCode
                | BillingDomainError::ForbiddenNaDrugText => (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "INVALID_PHILHEALTH_CLAIM",
                    "PhilHealth Case Rate or CF4 payload failed validation.",
                ),
                BillingDomainError::ExternalPhilHealthNotWired => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "PHILHEALTH_TRANSPORT_UNAVAILABLE",
                    "External PhilHealth PILOT/LIVE gateway is not enabled.",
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

#[derive(Debug, Serialize)]
struct PhilHealthCaseRatesPreview {
    account_id: BillingAccountId,
    rollout_state: RolloutState,
    case_rate: CaseRateBenefit,
    filing_sla: FilingSlaStatus,
}

/// Builds the nested Axum 0.8 router for `his-billing` without a live database pool.
pub fn router() -> Router {
    router_with_pool(None)
}

/// Builds the nested Axum 0.8 router for `his-billing` with optional `TenantTx` PostgreSQL pool.
pub fn router_with_pool(pool: Option<PgPool>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/accounts/{id}", get(get_account_review))
        .route(
            "/accounts/{id}/philhealth/case-rates-preview",
            get(get_case_rates_preview),
        )
        .route(
            "/accounts/{id}/diagnosis-pointers",
            post(link_diagnosis_pointers),
        )
        .with_state(pool)
}

async fn health() -> Json<ModuleHealth> {
    Json(ModuleHealth {
        module: "his-billing",
        status: "ready",
    })
}

async fn get_account_review(
    State(pool): State<Option<PgPool>>,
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

    if let Some(pg_pool) = pool {
        let _exists = PgBillingAccountRepository::new(pg_pool)
            .account_exists(tenant_id, account_id)
            .await
            .context("failed to verify billing account existence via TenantTx")?;
    }

    Ok(Json(BillingAccountPreview {
        module: "his-billing",
        tenant_id,
        account_id,
    }))
}

async fn get_case_rates_preview(
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<PhilHealthCaseRatesPreview>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let _tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for PhilHealth case-rates preview")?;
    let account_id =
        BillingAccountId::parse(&id).context("failed to parse billing account path parameter")?;

    let case_rate = CaseRateBenefit::new(
        CaseRateCodeSystem::Icd10AnnexA,
        "J15.9",
        CaseRateRank::First,
        MoneyCents::non_negative(1_950_000).context("invalid total benefit")?,
        MoneyCents::non_negative(1_365_000).context("invalid facility fee")?,
        MoneyCents::non_negative(585_000).context("invalid professional fee")?,
    )
    .context("failed to construct sample All Case Rates split")?;

    let discharge = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap_or(NaiveDate::MIN);
    let filing = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap_or(NaiveDate::MIN);
    let filing_sla =
        evaluate_philhealth_60_day_sla(discharge, filing).context("failed SLA calculation")?;

    Ok(Json(PhilHealthCaseRatesPreview {
        account_id,
        rollout_state: RolloutState::StagedMock,
        case_rate,
        filing_sla,
    }))
}

#[derive(Debug, Deserialize)]
struct DiagnosisPointerLinkRequest {
    cpt_code: String,
    modifier_2digit: Option<String>,
    icd10_pointers: Vec<String>,
}

#[derive(Debug, Serialize)]
struct DiagnosisPointerLinkResponse {
    account_id: BillingAccountId,
    cpt_code: String,
    linked_icd10_count: usize,
}

async fn link_diagnosis_pointers(
    State(pool): State<Option<PgPool>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<DiagnosisPointerLinkRequest>,
) -> Result<Json<DiagnosisPointerLinkResponse>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for diagnosis pointer link")?;
    let account_id =
        BillingAccountId::parse(&id).context("failed to parse billing account path parameter")?;

    validate_diagnosis_pointer_links(
        &payload.cpt_code,
        payload.modifier_2digit.as_deref(),
        &payload.icd10_pointers,
    )
    .context("diagnosis pointer link validation failed")?;

    if let Some(pg_pool) = pool {
        PgBillingAccountRepository::new(pg_pool)
            .persist_diagnosis_pointer_links(
                tenant_id,
                account_id,
                &payload.cpt_code,
                payload.modifier_2digit.as_deref(),
                &payload.icd10_pointers,
            )
            .await
            .context("failed to persist diagnosis pointer links via TenantTx")?;
    }

    Ok(Json(DiagnosisPointerLinkResponse {
        account_id,
        cpt_code: payload.cpt_code,
        linked_icd10_count: payload.icd10_pointers.len(),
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

    #[tokio::test]
    async fn case_rates_and_cf4_preview_route_returns_staged_mock() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/accounts/44444444-4444-4444-8444-444444444444/philhealth/case-rates-preview")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn diagnosis_pointer_route_rejects_unlinked_icd10_and_accepts_valid_link() {
        let bad = router()
            .oneshot(
                Request::builder()
                    .method(http::Method::POST)
                    .uri("/accounts/44444444-4444-4444-8444-444444444444/diagnosis-pointers")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(http::header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"cpt_code":"99223","modifier_2digit":"25","icd10_pointers":[]}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(bad.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let ok = router()
            .oneshot(
                Request::builder()
                    .method(http::Method::POST)
                    .uri("/accounts/44444444-4444-4444-8444-444444444444/diagnosis-pointers")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(http::header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"cpt_code":"99223","modifier_2digit":"25","icd10_pointers":["J15.9"]}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(ok.status(), StatusCode::OK);
    }
}
