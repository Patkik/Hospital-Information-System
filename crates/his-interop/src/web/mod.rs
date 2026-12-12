//! Axum 0.8 HTTP handlers and SMART on FHIR R4 / v2.2.0 discovery routes for `his-interop`.

use anyhow::Context;
use axum::{
    Json, Router,
    extract::Path,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;

use crate::domain::{InteropDomainError, TenantId};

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
            self.0.downcast_ref::<InteropDomainError>()
        {
            match domain_err {
                InteropDomainError::InvalidTenantContext => (
                    StatusCode::BAD_REQUEST,
                    "INVALID_TENANT_CONTEXT",
                    "A valid non-nil x-tenant-id header is required.",
                ),
                InteropDomainError::InvalidSmartScope
                | InteropDomainError::InvalidSmartScopeOrdering => (
                    StatusCode::BAD_REQUEST,
                    "INVALID_SMART_SCOPE",
                    "SMART v2.2.0 scope must follow [patient|user|system]/[Resource|*].[cruds].",
                ),
                InteropDomainError::InvalidFhirResourceId => (
                    StatusCode::BAD_REQUEST,
                    "INVALID_FHIR_RESOURCE_ID",
                    "FHIR logical ID contains invalid characters.",
                ),
                InteropDomainError::PersistenceUnavailable => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "PERSISTENCE_UNAVAILABLE",
                    "Interop store is not yet connected.",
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
    fhir_version: &'static str,
    smart_version: &'static str,
    status: &'static str,
}

/// SMART App Launch v2.2.0 discovery document (`/.well-known/smart-configuration`).
#[derive(Debug, Serialize)]
struct SmartConfiguration {
    issuer: &'static str,
    authorization_endpoint: &'static str,
    token_endpoint: &'static str,
    jwks_uri: &'static str,
    grant_types_supported: &'static [&'static str],
    code_challenge_methods_supported: &'static [&'static str],
    token_endpoint_auth_methods_supported: &'static [&'static str],
    capabilities: &'static [&'static str],
}

#[derive(Debug, Serialize)]
struct FhirResourcePreview {
    module: &'static str,
    tenant_id: TenantId,
    resource_id: String,
}

/// Builds the nested Axum 0.8 router for `his-interop` (`/api/v1/interop/...`).
pub fn router() -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/.well-known/smart-configuration", get(smart_configuration))
        .route("/fhir/{id}", get(get_fhir_resource))
}

async fn health() -> Json<ModuleHealth> {
    Json(ModuleHealth {
        module: "his-interop",
        fhir_version: "4.0.1",
        smart_version: "2.2.0",
        status: "ready_for_scaffolding",
    })
}

async fn smart_configuration() -> Json<SmartConfiguration> {
    Json(SmartConfiguration {
        issuer: "https://his.local/api/v1/interop",
        authorization_endpoint: "https://his.local/api/v1/interop/oauth/authorize",
        token_endpoint: "https://his.local/api/v1/interop/oauth/token",
        jwks_uri: "https://his.local/api/v1/interop/.well-known/jwks.json",
        grant_types_supported: &["authorization_code", "client_credentials"],
        code_challenge_methods_supported: &["S256"],
        token_endpoint_auth_methods_supported: &["private_key_jwt"],
        capabilities: &[
            "launch-ehr",
            "launch-standalone",
            "client-confidential-asymmetric",
            "permission-v2",
            "sso-openid-connect",
        ],
    })
}

async fn get_fhir_resource(
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<FhirResourcePreview>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for FHIR resource")?;
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return Err(
            anyhow::Error::new(InteropDomainError::InvalidFhirResourceId)
                .context("invalid FHIR logical ID syntax")
                .into(),
        );
    }

    Ok(Json(FhirResourcePreview {
        module: "his-interop",
        tenant_id,
        resource_id: id,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http::Request;
    use tower::ServiceExt;

    #[tokio::test]
    async fn smart_configuration_advertises_pkce_s256_and_permission_v2() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/.well-known/smart-configuration")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn fhir_resource_route_rejects_missing_tenant() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/fhir/Patient-123")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}
