//! Axum 0.8 Modular Monolith router and BFF capability-vector endpoints.

use std::sync::Arc;

use anyhow::Context;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use tower_http::trace::TraceLayer;

use crate::domain::{
    AuthzClient, AuthzObject, BffDomainError, CapabilityEnvelope, CapabilityVector, TenantId,
};

const TENANT_HEADER: &str = "x-tenant-id";
const SUBJECT_HEADER: &str = "x-his-subject";

/// Shared application state for the `his-bff` Axum 0.8 router.
#[derive(Clone)]
pub struct BffState {
    pub authz: Arc<dyn AuthzClient>,
}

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
            if let Some(domain_err) = self.0.downcast_ref::<BffDomainError>() {
                match domain_err {
                    BffDomainError::InvalidTenantContext => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_TENANT_CONTEXT",
                        "A valid non-nil x-tenant-id header is required.",
                    ),
                    BffDomainError::Unauthenticated => (
                        StatusCode::UNAUTHORIZED,
                        "UNAUTHENTICATED",
                        "Authenticated BFF session is required.",
                    ),
                    BffDomainError::UnsupportedAuthzResourceType => (
                        StatusCode::BAD_REQUEST,
                        "UNSUPPORTED_RESOURCE_TYPE",
                        "Authorization resource type is not recognized.",
                    ),
                    BffDomainError::InvalidResourceId => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_RESOURCE_ID",
                        "Resource identifier contains invalid characters.",
                    ),
                    BffDomainError::InsecureSessionPolicy => (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "INSECURE_SESSION_POLICY",
                        "Server session policy failed zero-trust validation.",
                    ),
                    BffDomainError::AuthzUnavailable => (
                        StatusCode::SERVICE_UNAVAILABLE,
                        "AUTHZ_UNAVAILABLE",
                        "Authorization service is unavailable.",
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
struct ServiceHealth {
    service: &'static str,
    architecture: &'static str,
    status: &'static str,
}

#[derive(Debug, Serialize)]
struct CapabilitySubjectView {
    object: String,
    tenant_id: TenantId,
}

/// Composes the single deployable Modular Monolith Axum 0.8 router mounting all 6 domain modules.
pub fn build_router(state: BffState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route(
            "/api/v1/capabilities/{resource_type}/{id}",
            get(get_capabilities),
        )
        .with_state(state)
        .nest("/api/v1/admitting", his_admitting::web::router())
        .nest("/api/v1/charting", his_charting::web::router())
        .nest("/api/v1/orders-mar", his_orders_mar::web::router())
        .nest("/api/v1/inventory", his_inventory::web::router())
        .nest("/api/v1/billing", his_billing::web::router())
        .nest("/api/v1/interop", his_interop::web::router())
        .layer(TraceLayer::new_for_http())
}

async fn health() -> Json<CapabilityEnvelope<ServiceHealth>> {
    Json(CapabilityEnvelope {
        data: ServiceHealth {
            service: "his-bff",
            architecture: "evolutionary-modular-monolith",
            status: "ok",
        },
        capabilities: CapabilityVector::deny_all(),
    })
}

async fn get_capabilities(
    State(state): State<BffState>,
    headers: HeaderMap,
    Path((resource_type, id)): Path<(String, String)>,
) -> Result<Json<CapabilityEnvelope<CapabilitySubjectView>>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id = TenantId::parse(raw_tenant)
        .context("failed to parse tenant context for capability check")?;

    let subject = headers
        .get(SUBJECT_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            anyhow::Error::new(BffDomainError::Unauthenticated)
                .context("missing authenticated BFF subject context")
        })?;

    let object = AuthzObject::parse(&resource_type, &id)
        .context("failed to validate OpenFGA target object")?;
    let capabilities = state
        .authz
        .evaluate_capabilities(tenant_id, subject, &object)
        .context("OpenFGA capability vector evaluation failed")?;

    Ok(Json(CapabilityEnvelope {
        data: CapabilitySubjectView {
            object: object.as_fga_object(),
            tenant_id,
        },
        capabilities,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::FailClosedOpenFgaClient;
    use axum::body::Body;
    use http::Request;
    use tower::ServiceExt;

    fn test_router() -> Router {
        build_router(BffState {
            authz: Arc::new(FailClosedOpenFgaClient),
        })
    }

    #[tokio::test]
    async fn monolith_mounts_all_six_domain_modules() {
        let paths = [
            "/health",
            "/api/v1/admitting/health",
            "/api/v1/charting/health",
            "/api/v1/orders-mar/health",
            "/api/v1/inventory/health",
            "/api/v1/billing/health",
            "/api/v1/interop/health",
            "/api/v1/interop/.well-known/smart-configuration",
        ];

        for path in paths {
            let response = test_router()
                .oneshot(
                    Request::builder()
                        .uri(path)
                        .body(Body::empty())
                        .expect("request"),
                )
                .await
                .expect("response");
            assert_eq!(
                response.status(),
                StatusCode::OK,
                "expected 200 OK for {path}"
            );
        }
    }

    #[tokio::test]
    async fn capabilities_endpoint_requires_auth_and_fails_closed() {
        let unauth = test_router()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/capabilities/patient_chart/mrn-1001")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

        let authed = test_router()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/capabilities/patient_chart/mrn-1001")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(SUBJECT_HEADER, "user:nurse_a")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(authed.status(), StatusCode::OK);
    }
}
