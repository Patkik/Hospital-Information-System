//! Axum 0.8 Modular Monolith router, CSRF header guard, Passkey/PKCE auth, and capability endpoints.

use std::sync::Arc;

use anyhow::Context;
use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use tower_http::trace::TraceLayer;
use uuid::Uuid;

use crate::domain::{
    AuthzCheckOptions, AuthzClient, AuthzObject, BffDomainError, CapabilityEnvelope,
    CapabilityVector, PasskeyAuthChallenge, PkceS256, SessionCookiePolicy, TenantId,
};

const TENANT_HEADER: &str = "x-tenant-id";
const SUBJECT_HEADER: &str = "x-his-subject";
const CSRF_HEADER: &str = "x-requested-with";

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
                    BffDomainError::MissingCsrfHeader => (
                        StatusCode::FORBIDDEN,
                        "CSRF_HEADER_REQUIRED",
                        "State-changing requests require a non-empty X-Requested-With header.",
                    ),
                    BffDomainError::PkceVerificationFailed => (
                        StatusCode::BAD_REQUEST,
                        "PKCE_VERIFICATION_FAILED",
                        "OAuth 2.1 PKCE S256 challenge verification failed.",
                    ),
                    BffDomainError::PasskeyOriginMismatch => (
                        StatusCode::FORBIDDEN,
                        "PASSKEY_ORIGIN_MISMATCH",
                        "WebAuthn origin validation failed.",
                    ),
                    BffDomainError::InvalidSessionToken => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_SESSION_TOKEN",
                        "Session token format failed zero-trust checks.",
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

#[derive(Debug, Deserialize)]
struct PasskeyChallengeRequest {
    origin: String,
}

#[derive(Debug, Deserialize)]
struct VerifyPkceRequest {
    code_verifier: String,
    expected_challenge: String,
}

#[derive(Debug, Serialize)]
struct BffSessionEstablished {
    authenticated: bool,
    cookie_policy: &'static str,
    raw_oauth_tokens_exposed: bool,
}

async fn require_x_requested_with(req: Request, next: Next) -> Result<Response, AppError> {
    let mutating = matches!(
        *req.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    if mutating {
        let valid = req
            .headers()
            .get(CSRF_HEADER)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| !v.trim().is_empty());
        if !valid {
            return Err(anyhow::Error::new(BffDomainError::MissingCsrfHeader)
                .context("CSRF X-Requested-With check failed")
                .into());
        }
    }
    Ok(next.run(req).await)
}

/// Composes the single deployable Modular Monolith Axum 0.8 router mounting all 7 domain modules.
pub fn build_router(state: BffState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/v1/auth/passkey/challenge", post(passkey_challenge))
        .route(
            "/api/v1/auth/session/verify-pkce",
            post(verify_pkce_session),
        )
        .route(
            "/api/v1/capabilities/{resource_type}/{id}",
            get(get_capabilities),
        )
        .route("/api/v1/shifts/sign-in", post(sign_in_shift))
        .route("/api/v1/shifts/sign-out", post(sign_out_shift))
        .with_state(state)
        .nest("/api/v1/admin", his_admin::web::router())
        .nest("/api/v1/admitting", his_admitting::web::router())
        .nest("/api/v1/charting", his_charting::web::router())
        .nest("/api/v1/orders-mar", his_orders_mar::web::router())
        .nest("/api/v1/inventory", his_inventory::web::router())
        .nest("/api/v1/billing", his_billing::web::router())
        .nest("/api/v1/interop", his_interop::web::router())
        .layer(middleware::from_fn(require_x_requested_with))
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

async fn passkey_challenge(
    Json(req): Json<PasskeyChallengeRequest>,
) -> Result<Json<PasskeyAuthChallenge>, AppError> {
    let challenge = PasskeyAuthChallenge::new(
        "his.local",
        "https://his.local",
        Uuid::new_v4().simple().to_string(),
    );
    challenge
        .validate_origin(&req.origin)
        .context("passkey challenge origin check failed")?;
    Ok(Json(challenge))
}

async fn verify_pkce_session(Json(req): Json<VerifyPkceRequest>) -> Result<Response, AppError> {
    PkceS256::verify(&req.code_verifier, &req.expected_challenge)
        .context("OAuth 2.1 PKCE S256 verification failed")?;

    let opaque_sid = format!("sid-{}", Uuid::new_v4().simple());
    let cookie_header = SessionCookiePolicy::hardened()
        .build_set_cookie_header(&opaque_sid)
        .context("failed to build hardened __Host-his_sid cookie")?;

    let mut response = Json(BffSessionEstablished {
        authenticated: true,
        cookie_policy: "HttpOnly; Secure; SameSite=Strict; Path=/",
        raw_oauth_tokens_exposed: false,
    })
    .into_response();
    let header_value =
        HeaderValue::from_str(&cookie_header).context("invalid Set-Cookie header encoding")?;
    response
        .headers_mut()
        .insert(header::SET_COOKIE, header_value);
    Ok(response)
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
    let consistency_opt = match headers
        .get("x-his-consistency")
        .and_then(|v| v.to_str().ok())
    {
        Some("higher") => AuthzCheckOptions::higher_consistency(),
        _ => AuthzCheckOptions::minimize_latency(),
    };
    let capabilities = state
        .authz
        .evaluate_capabilities(tenant_id, subject, &object, consistency_opt)
        .await
        .context("OpenFGA capability vector evaluation failed")?;

    Ok(Json(CapabilityEnvelope {
        data: CapabilitySubjectView {
            object: object.as_fga_object(),
            tenant_id,
        },
        capabilities,
    }))
}

#[derive(Debug, Deserialize)]
struct ShiftLifecycleRequest {
    shift_id: String,
    duration_hours: Option<u8>,
    shift_start_rfc3339: Option<String>,
}

#[derive(Debug, Serialize)]
struct ShiftLifecycleStatus {
    shift_id: String,
    active: bool,
    consistency: &'static str,
}

fn extract_tenant_and_subject(headers: &HeaderMap) -> Result<(TenantId, String), AppError> {
    let raw_tenant = headers
        .get(TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let tenant_id = TenantId::parse(raw_tenant)
        .context("failed to parse tenant context for shift lifecycle")?;
    let subject = headers
        .get(SUBJECT_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            anyhow::Error::new(BffDomainError::Unauthenticated)
                .context("missing authenticated BFF subject context")
        })?;
    Ok((tenant_id, subject.to_owned()))
}

async fn sign_in_shift(
    State(state): State<BffState>,
    headers: HeaderMap,
    Json(req): Json<ShiftLifecycleRequest>,
) -> Result<Json<CapabilityEnvelope<ShiftLifecycleStatus>>, AppError> {
    let (tenant_id, subject) = extract_tenant_and_subject(&headers)?;
    let duration_secs = if req.duration_hours == Some(12) {
        "43200s"
    } else {
        "28800s"
    };
    let start = req
        .shift_start_rfc3339
        .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());
    state
        .authz
        .write_shift_tuple(
            tenant_id,
            &req.shift_id,
            &subject,
            "clinician",
            &start,
            duration_secs,
        )
        .await
        .context("failed to write OpenFGA shift sign-in tuple")?;

    Ok(Json(CapabilityEnvelope {
        data: ShiftLifecycleStatus {
            shift_id: req.shift_id,
            active: true,
            consistency: "HIGHER_CONSISTENCY",
        },
        capabilities: CapabilityVector {
            can_view: true,
            can_edit: true,
            can_delete: false,
            can_share: false,
        },
    }))
}

async fn sign_out_shift(
    State(state): State<BffState>,
    headers: HeaderMap,
    Json(req): Json<ShiftLifecycleRequest>,
) -> Result<Json<CapabilityEnvelope<ShiftLifecycleStatus>>, AppError> {
    let (tenant_id, subject) = extract_tenant_and_subject(&headers)?;
    state
        .authz
        .delete_shift_tuple(tenant_id, &req.shift_id, &subject, "clinician")
        .await
        .context("failed to delete OpenFGA shift tuple on sign-out")?;

    Ok(Json(CapabilityEnvelope {
        data: ShiftLifecycleStatus {
            shift_id: req.shift_id,
            active: false,
            consistency: "HIGHER_CONSISTENCY",
        },
        capabilities: CapabilityVector::deny_all(),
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
    async fn monolith_mounts_all_domain_modules() {
        let paths = [
            "/health",
            "/api/v1/admin/health",
            "/api/v1/admitting/health",
            "/api/v1/charting/health",
            "/api/v1/orders-mar/health",
            "/api/v1/inventory/health",
            "/api/v1/billing/health",
            "/api/v1/interop/health",
            "/api/v1/interop/.well-known/smart-configuration",
            "/api/v1/interop/metadata",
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

    #[tokio::test]
    async fn mutating_post_requires_x_requested_with_and_pkce_emits_strict_cookie() {
        let missing_csrf = test_router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/passkey/challenge")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"origin":"https://his.local"}"#))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(missing_csrf.status(), StatusCode::FORBIDDEN);

        let bad_pkce = test_router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/session/verify-pkce")
                    .header(CSRF_HEADER, "his-ui")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"code_verifier":"short","expected_challenge":"abc"}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(bad_pkce.status(), StatusCode::BAD_REQUEST);

        let ok_pkce = test_router()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/session/verify-pkce")
                    .header(CSRF_HEADER, "his-ui")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"code_verifier":"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk","expected_challenge":"E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(ok_pkce.status(), StatusCode::OK);
        let set_cookie = ok_pkce
            .headers()
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .expect("Set-Cookie header");
        assert!(set_cookie.starts_with("__Host-his_sid="));
        assert!(set_cookie.contains("SameSite=Strict"));
        assert!(!set_cookie.contains("access_token"));
    }

    #[tokio::test]
    async fn shift_sign_out_requires_csrf_and_returns_deny_all_capabilities() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let srv = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.expect("accept");
            let mut buf = vec![0u8; 2048];
            let _ = tokio::io::AsyncReadExt::read(&mut sock, &mut buf).await;
            let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
            tokio::io::AsyncWriteExt::write_all(&mut sock, resp.as_bytes())
                .await
                .expect("write");
        });

        let client = crate::infrastructure::HttpOpenFgaClient::new(
            crate::infrastructure::OpenFgaConfig {
                api_url: format!("http://{addr}"),
                store_id: "01JTESTSTORE".to_owned(),
                authorization_model_id: None,
            },
            std::time::Duration::from_secs(2),
        )
        .expect("client");
        let app = build_router(BffState {
            authz: Arc::new(client),
        });

        let resp = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/shifts/sign-out")
                    .header(CSRF_HEADER, "his-desktop")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(SUBJECT_HEADER, "user:nurse_elena")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"shift_id":"shift-ms1"}"#))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), 4096)
            .await
            .expect("bytes");
        let v: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(v["data"]["active"], false);
        assert_eq!(v["data"]["consistency"], "HIGHER_CONSISTENCY");
        assert_eq!(v["capabilities"]["can_view"], false);
        assert_eq!(v["capabilities"]["can_edit"], false);
        srv.await.expect("srv");
    }
}
