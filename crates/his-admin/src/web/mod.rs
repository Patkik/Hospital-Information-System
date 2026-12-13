//! Axum 0.8 HTTP handlers and router definitions for `his-admin`.

use anyhow::Context;
use axum::{
    Json, Router,
    extract::Path,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::domain::{
    AdminDomainError, FeatureFlagAuditRecord, ModuleKey, PHILHEALTH_MODULES, RolloutState,
    RolloutTransitionRequest, TenantId, authorize_transition,
};

const TENANT_HEADER: &str = "x-tenant-id";
const SYS_ADMIN_CAP_HEADER: &str = "x-openfga-can-toggle";
const SUBJECT_HEADER: &str = "x-his-subject";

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
            if let Some(domain_err) = self.0.downcast_ref::<AdminDomainError>() {
                match domain_err {
                    AdminDomainError::InvalidTenantContext => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_TENANT_CONTEXT",
                        "A valid non-nil x-tenant-id header is required.",
                    ),
                    AdminDomainError::InvalidModuleKey => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_MODULE_KEY",
                        "Module key must follow lowercase <domain>.<capability> format.",
                    ),
                    AdminDomainError::InvalidRolloutState => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_ROLLOUT_STATE",
                        "Rollout state must be STAGED_MOCK, PILOT, or LIVE.",
                    ),
                    AdminDomainError::ModuleNotFound => (
                        StatusCode::NOT_FOUND,
                        "MODULE_NOT_FOUND",
                        "Module key is not registered in admin_module_registry.",
                    ),
                    AdminDomainError::ForbiddenNotSysAdmin => (
                        StatusCode::FORBIDDEN,
                        "FORBIDDEN_NOT_SYS_ADMIN",
                        "OpenFGA feature_flag#can_toggle is required to change rollout state.",
                    ),
                    AdminDomainError::InvalidActor => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_ACTOR",
                        "Authenticated actor header is required for feature flag audit.",
                    ),
                    AdminDomainError::ExternalCallBlockedInStagedMock => (
                        StatusCode::CONFLICT,
                        "STAGED_MOCK_ACTIVE",
                        "External PhilHealth transmission is disabled in STAGED_MOCK mode.",
                    ),
                    AdminDomainError::PersistenceUnavailable => (
                        StatusCode::SERVICE_UNAVAILABLE,
                        "PERSISTENCE_UNAVAILABLE",
                        "Admin feature-flag store is not yet connected.",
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
struct ModuleRolloutView {
    module_key: String,
    rollout_state: &'static str,
    tenant_id: TenantId,
}

#[derive(Debug, Deserialize)]
struct TransitionPayload {
    target_state: String,
}

/// Builds the nested Axum 0.8 router for `his-admin` (`/api/v1/admin/...`).
pub fn router() -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/modules/{module_key}", get(get_module_rollout))
        .route("/modules/{module_key}/rollout", post(transition_rollout))
}

async fn health() -> Json<ModuleHealth> {
    Json(ModuleHealth {
        module: "his-admin",
        status: "ready_for_scaffolding",
    })
}

async fn get_module_rollout(
    headers: HeaderMap,
    Path(module_key): Path<String>,
) -> Result<Json<ModuleRolloutView>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for admin module lookup")?;
    let parsed_key =
        ModuleKey::parse(&module_key).context("failed to parse module_key path parameter")?;

    if !PHILHEALTH_MODULES.contains(&parsed_key.as_str()) {
        return Err(anyhow::Error::new(AdminDomainError::ModuleNotFound)
            .context("module key absent from registered PhilHealth module catalog")
            .into());
    }

    Ok(Json(ModuleRolloutView {
        module_key: parsed_key.as_str().to_owned(),
        rollout_state: RolloutState::StagedMock.as_str(),
        tenant_id,
    }))
}

async fn transition_rollout(
    headers: HeaderMap,
    Path(module_key): Path<String>,
    Json(payload): Json<TransitionPayload>,
) -> Result<Json<FeatureFlagAuditRecord>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for rollout transition")?;
    let parsed_key =
        ModuleKey::parse(&module_key).context("failed to parse module_key path parameter")?;
    if !PHILHEALTH_MODULES.contains(&parsed_key.as_str()) {
        return Err(anyhow::Error::new(AdminDomainError::ModuleNotFound)
            .context("module key absent from registered PhilHealth module catalog")
            .into());
    }

    let target_state =
        RolloutState::parse(&payload.target_state).context("invalid target rollout state")?;
    let is_sys_admin_authorized = headers
        .get(SYS_ADMIN_CAP_HEADER)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|v| v.trim() == "true");
    let actor_id = headers
        .get(SUBJECT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();

    let audit = authorize_transition(
        RolloutTransitionRequest {
            tenant_id,
            module_key: parsed_key,
            from_state: RolloutState::StagedMock,
            target_state,
            actor_id,
            is_sys_admin_authorized,
        },
        Utc::now(),
    )
    .context("rollout transition authorization failed")?;

    Ok(Json(audit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http::{Method, Request, header};
    use tower::ServiceExt;

    #[tokio::test]
    async fn module_route_rejects_missing_tenant() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/modules/philhealth.ecews")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn philhealth_staged_mock_route_returns_staged_mock_and_rejects_unknown() {
        let ok_res = router()
            .oneshot(
                Request::builder()
                    .uri("/modules/philhealth.ecews")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(ok_res.status(), StatusCode::OK);

        let missing_res = router()
            .oneshot(
                Request::builder()
                    .uri("/modules/unknown.capability")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(missing_res.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn philhealth_staged_mock_rollout_route_enforces_sys_admin_capability() {
        let denied = router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/modules/philhealth.ecews/rollout")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(SUBJECT_HEADER, "user:admin_a")
                    .header(SYS_ADMIN_CAP_HEADER, "false")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"target_state":"PILOT"}"#))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);

        let allowed = router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/modules/philhealth.ecews/rollout")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(SUBJECT_HEADER, "user:sysadm_a")
                    .header(SYS_ADMIN_CAP_HEADER, "true")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"target_state":"PILOT"}"#))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(allowed.status(), StatusCode::OK);
    }
}
