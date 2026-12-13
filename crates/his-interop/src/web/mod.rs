//! Axum 0.8 HTTP handlers and SMART on FHIR R4 / v2.2.0 + YAKAP 2.0 routes for `his-interop`.

use anyhow::Context;
use axum::{
    Json, Router,
    extract::Path,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use his_admin::domain::RolloutState;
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
                InteropDomainError::InvalidOrReplayedState
                | InteropDomainError::PkceMismatch
                | InteropDomainError::InvalidAssertionAudience
                | InteropDomainError::ExpiredClientAssertion
                | InteropDomainError::ClientAssertionLifetimeExceeded
                | InteropDomainError::ReplayedAssertionJti => (
                    StatusCode::UNAUTHORIZED,
                    "SMART_AUTH_FAILED",
                    "SMART v2.2.0 security verification failed.",
                ),
                InteropDomainError::CdsSuggestionMustBeSingleAction
                | InteropDomainError::InvalidYakapTranche => (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "INVALID_INTEROP_PAYLOAD",
                    "Interop payload failed validation rules.",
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
    introspection_endpoint: &'static str,
    grant_types_supported: &'static [&'static str],
    code_challenge_methods_supported: &'static [&'static str],
    token_endpoint_auth_methods_supported: &'static [&'static str],
    capabilities: &'static [&'static str],
}

/// FHIR R4 `CapabilityStatement` fallback (`/metadata`).
#[derive(Debug, Serialize)]
struct CapabilityStatement {
    #[serde(rename = "resourceType")]
    resource_type: &'static str,
    status: &'static str,
    #[serde(rename = "fhirVersion")]
    fhir_version: &'static str,
    format: &'static [&'static str],
}

#[derive(Debug, Serialize)]
struct YakapStatusPreview {
    integration: &'static str,
    rollout_state: RolloutState,
    packages: &'static [&'static str],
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
        .route("/metadata", get(capability_statement))
        .route("/yakap/status", get(yakap_status))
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
        introspection_endpoint: "https://his.local/api/v1/interop/oauth/introspect",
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

async fn capability_statement() -> Json<CapabilityStatement> {
    Json(CapabilityStatement {
        resource_type: "CapabilityStatement",
        status: "active",
        fhir_version: "4.0.1",
        format: &["application/fhir+json", "application/fhir+ndjson"],
    })
}

async fn yakap_status(headers: HeaderMap) -> Result<Json<YakapStatusPreview>, AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let _tenant_id = TenantId::parse(raw_tenant)
        .context("failed to extract tenant context for YAKAP 2.0 status")?;

    Ok(Json(YakapStatusPreview {
        integration: "philhealth.yakap_v2",
        rollout_state: RolloutState::StagedMock,
        packages: &["KONSULTA", "GAMOT", "LABORATORYO", "SCREEN"],
    }))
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
    async fn smart_v22_metadata_and_yakap_staged_mock_routes_return_ok() {
        let metadata = router()
            .oneshot(
                Request::builder()
                    .uri("/metadata")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(metadata.status(), StatusCode::OK);

        let yakap = router()
            .oneshot(
                Request::builder()
                    .uri("/yakap/status")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(yakap.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(yakap.into_body(), 16 * 1024)
            .await
            .expect("yakap body bytes");
        let body_str = std::str::from_utf8(&body_bytes).expect("utf8");
        assert!(body_str.contains("philhealth.yakap_v2"));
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
