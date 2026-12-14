//! Axum 0.8 Modular Monolith router, CSRF header guard, Passkey/PKCE auth, and capability endpoints.

use std::sync::Arc;

use anyhow::Context;
use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use tower_http::trace::TraceLayer;
use uuid::Uuid;

use crate::{
    domain::{
        AuthzCheckOptions, AuthzClient, AuthzObject, BffDomainError, CapabilityEnvelope,
        CapabilityVector, PasskeyAuthChallenge, PkceS256, SessionCookiePolicy, TenantId,
    },
    infrastructure::{InMemoryBffSessionStore, extract_cookie_value},
};

const TENANT_HEADER: &str = "x-tenant-id";
const SUBJECT_HEADER: &str = "x-his-subject";
const CSRF_HEADER: &str = "x-requested-with";
const ADMIN_TOGGLE_HEADER: &str = "x-openfga-can-toggle";

/// Default allowlisted Tauri WebView and local dev origins for strict CORS.
#[must_use]
pub fn default_allowed_origins() -> Vec<String> {
    vec![
        "http://localhost:1420".to_owned(),
        "http://127.0.0.1:1420".to_owned(),
        "tauri://localhost".to_owned(),
    ]
}

/// Shared application state for the `his-bff` Axum 0.8 router.
#[derive(Clone)]
pub struct BffState {
    pub authz: Arc<dyn AuthzClient>,
    pub sessions: Arc<InMemoryBffSessionStore>,
    pub pg_pool: Option<PgPool>,
    pub allowed_origins: Arc<Vec<String>>,
}

impl BffState {
    /// Constructs a hardened `BffState` with in-memory session registry and default CORS allowlist.
    #[must_use]
    pub fn new(authz: Arc<dyn AuthzClient>) -> Self {
        Self {
            authz,
            sessions: Arc::new(InMemoryBffSessionStore::new()),
            pg_pool: None,
            allowed_origins: Arc::new(default_allowed_origins()),
        }
    }

    #[must_use]
    pub fn with_pg_pool(mut self, pg_pool: Option<PgPool>) -> Self {
        self.pg_pool = pg_pool;
        self
    }

    #[must_use]
    pub fn with_allowed_origins(mut self, origins: Vec<String>) -> Self {
        self.allowed_origins = Arc::new(origins);
        self
    }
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
                    BffDomainError::InvalidShiftDuration => (
                        StatusCode::BAD_REQUEST,
                        "INVALID_SHIFT_DURATION",
                        "Shift duration must be 8 or 12 hours.",
                    ),
                    BffDomainError::Forbidden => (
                        StatusCode::FORBIDDEN,
                        "FORBIDDEN",
                        "Action denied by OpenFGA authorization policy.",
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
    tenant_id: String,
    subject_user_id: String,
}

#[derive(Debug, Serialize)]
struct BffSessionEstablished {
    authenticated: bool,
    cookie_policy: &'static str,
    raw_oauth_tokens_exposed: bool,
}

async fn cors_allowlist_middleware(
    State(state): State<BffState>,
    req: Request,
    next: Next,
) -> Response {
    let matched_origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|orig| state.allowed_origins.iter().any(|allowed| allowed == orig))
        .and_then(|orig| HeaderValue::from_str(orig).ok());

    if *req.method() == Method::OPTIONS {
        let mut preflight = StatusCode::NO_CONTENT.into_response();
        apply_cors_headers(preflight.headers_mut(), matched_origin.as_ref());
        return preflight;
    }

    let mut response = next.run(req).await;
    apply_cors_headers(response.headers_mut(), matched_origin.as_ref());
    response
}

fn apply_cors_headers(headers: &mut HeaderMap, matched_origin: Option<&HeaderValue>) {
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    if let Some(origin) = matched_origin {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
            HeaderValue::from_static("true"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, OPTIONS"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static(
                "content-type, x-requested-with, x-tenant-id, x-his-consistency, x-smart-scope",
            ),
        );
    }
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

async fn require_bff_session(
    State(state): State<BffState>,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let cookie_header = req
        .headers()
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let sid = extract_cookie_value(cookie_header, "__Host-his_sid").ok_or_else(|| {
        anyhow::Error::new(BffDomainError::Unauthenticated)
            .context("missing __Host-his_sid session cookie")
    })?;
    let session = state.sessions.resolve_session(sid).ok_or_else(|| {
        anyhow::Error::new(BffDomainError::Unauthenticated)
            .context("invalid or expired __Host-his_sid session")
    })?;

    // Never trust client-supplied identity or capability headers: strip and replace from server session.
    req.headers_mut().remove(TENANT_HEADER);
    req.headers_mut().remove(SUBJECT_HEADER);
    req.headers_mut().remove(ADMIN_TOGGLE_HEADER);

    let tenant_val = HeaderValue::from_str(&session.tenant_id.to_string())
        .context("invalid server tenant_id encoding")?;
    let subject_val = HeaderValue::from_str(&session.subject_user_id)
        .context("invalid server subject_user_id encoding")?;
    req.headers_mut()
        .insert(HeaderName::from_static(TENANT_HEADER), tenant_val);
    req.headers_mut()
        .insert(HeaderName::from_static(SUBJECT_HEADER), subject_val);

    // Enforce OpenFGA checks for sys_admin feature flag rollout mutations before delegating to his-admin.
    let path = req.uri().path().to_owned();
    if *req.method() == Method::POST
        && let Some(rest) = path.strip_prefix("/api/v1/admin/modules/")
        && let Some(module_key) = rest.strip_suffix("/rollout")
    {
        let normalized_id = module_key.replace('.', "-");
        let object = AuthzObject::parse("feature_flag", &normalized_id)
            .context("invalid feature_flag target for rollout check")?;
        let caps = state
            .authz
            .evaluate_capabilities(
                session.tenant_id,
                &session.subject_user_id,
                &object,
                AuthzCheckOptions::higher_consistency(),
            )
            .await
            .context("OpenFGA sys_admin rollout check failed")?;
        if !caps.can_edit {
            return Err(anyhow::Error::new(BffDomainError::Forbidden)
                .context("sys_admin capability denied by OpenFGA")
                .into());
        }
        req.headers_mut().insert(
            HeaderName::from_static(ADMIN_TOGGLE_HEADER),
            HeaderValue::from_static("true"),
        );
    }

    Ok(next.run(req).await)
}

/// Composes the single deployable Modular Monolith Axum 0.8 router mounting all 7 domain modules.
pub fn build_router(state: BffState) -> Router {
    let protected_routes = Router::new()
        .route(
            "/api/v1/capabilities/{resource_type}/{id}",
            get(get_capabilities),
        )
        .route("/api/v1/shifts/sign-in", post(sign_in_shift))
        .route("/api/v1/shifts/sign-out", post(sign_out_shift))
        .with_state(state.clone())
        .nest(
            "/api/v1/admin",
            his_admin::web::router_with_pool(state.pg_pool.clone()),
        )
        .nest(
            "/api/v1/admitting",
            his_admitting::web::router_with_pool(state.pg_pool.clone()),
        )
        .nest(
            "/api/v1/charting",
            his_charting::web::router_with_pool(state.pg_pool.clone()),
        )
        .nest(
            "/api/v1/orders-mar",
            his_orders_mar::web::router_with_pool(state.pg_pool.clone()),
        )
        .nest("/api/v1/inventory", his_inventory::web::router())
        .nest(
            "/api/v1/billing",
            his_billing::web::router_with_pool(state.pg_pool.clone()),
        )
        .nest("/api/v1/interop", his_interop::web::router())
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_bff_session,
        ));

    Router::new()
        .route("/health", get(health))
        .route("/api/v1/auth/passkey/challenge", post(passkey_challenge))
        .route(
            "/api/v1/auth/session/verify-pkce",
            post(verify_pkce_session),
        )
        .with_state(state.clone())
        .merge(protected_routes)
        .layer(middleware::from_fn(require_x_requested_with))
        .layer(middleware::from_fn_with_state(
            state,
            cors_allowlist_middleware,
        ))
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

async fn verify_pkce_session(
    State(state): State<BffState>,
    Json(req): Json<VerifyPkceRequest>,
) -> Result<Response, AppError> {
    PkceS256::verify(&req.code_verifier, &req.expected_challenge)
        .context("OAuth 2.1 PKCE S256 verification failed")?;
    let tenant_id = TenantId::parse(&req.tenant_id)
        .context("valid non-nil tenant_id required for BFF session")?;
    let subject = req.subject_user_id.trim().to_owned();
    if subject.is_empty() {
        return Err(anyhow::Error::new(BffDomainError::Unauthenticated)
            .context("non-empty subject_user_id required for BFF session")
            .into());
    }

    let opaque_sid = format!("sid-{}", Uuid::new_v4().simple());
    state
        .sessions
        .create_session(opaque_sid.clone(), tenant_id, subject, 28_800);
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
    let duration_secs = match req.duration_hours {
        None | Some(8) => "28800s",
        Some(12) => "43200s",
        Some(_) => {
            return Err(anyhow::Error::new(BffDomainError::InvalidShiftDuration)
                .context("unsupported shift duration")
                .into());
        }
    };
    let shift_object =
        AuthzObject::parse("shift", &req.shift_id).context("invalid shift identifier")?;
    let start = chrono::Utc::now().to_rfc3339();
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

    let capabilities = state
        .authz
        .evaluate_capabilities(
            tenant_id,
            &subject,
            &shift_object,
            AuthzCheckOptions::higher_consistency(),
        )
        .await
        .context("OpenFGA capability check failed after shift sign-in")?;

    Ok(Json(CapabilityEnvelope {
        data: ShiftLifecycleStatus {
            shift_id: req.shift_id,
            active: true,
            consistency: "HIGHER_CONSISTENCY",
        },
        capabilities,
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
        build_router(BffState::new(Arc::new(FailClosedOpenFgaClient)))
    }

    async fn create_test_session_cookie(app: &Router, subject: &str) -> String {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/session/verify-pkce")
                    .header(CSRF_HEADER, "his-ui")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"code_verifier":"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk","expected_challenge":"E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM","tenant_id":"11111111-1111-4111-8111-111111111111","subject_user_id":"{subject}"}}"#
                    )))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(resp.status(), StatusCode::OK);
        resp.headers()
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .expect("Set-Cookie header")
            .to_owned()
    }

    #[tokio::test]
    async fn monolith_mounts_all_domain_modules() {
        let app = test_router();
        let health_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(health_resp.status(), StatusCode::OK);

        let unauth_nested = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/admin/modules/philhealth.ecews")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(unauth_nested.status(), StatusCode::UNAUTHORIZED);

        let cookie = create_test_session_cookie(&app, "user:nurse_a").await;
        let paths = [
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
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(path)
                        .header(header::COOKIE, &cookie)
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
        let app = test_router();
        let unauth = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/capabilities/patient_chart/mrn-1001")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(SUBJECT_HEADER, "user:spoofed")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

        let cookie = create_test_session_cookie(&app, "user:nurse_a").await;
        let authed = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/capabilities/patient_chart/mrn-1001")
                    .header(header::COOKIE, &cookie)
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
                        r#"{"code_verifier":"short","expected_challenge":"abc","tenant_id":"11111111-1111-4111-8111-111111111111","subject_user_id":"user:nurse_a"}"#,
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
                        r#"{"code_verifier":"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk","expected_challenge":"E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM","tenant_id":"11111111-1111-4111-8111-111111111111","subject_user_id":"user:nurse_a"}"#,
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
        let app = build_router(BffState::new(Arc::new(client)));
        let cookie = create_test_session_cookie(&app, "user:nurse_elena").await;

        let resp = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/shifts/sign-out")
                    .header(CSRF_HEADER, "his-desktop")
                    .header(header::COOKIE, &cookie)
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

    #[tokio::test]
    async fn spoofed_subject_and_forged_toggle_headers_fail_closed_without_session_or_openfga() {
        let app = test_router();

        // Forged x-his-subject without __Host-his_sid must be rejected with 401.
        let unauth_shift = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/shifts/sign-in")
                    .header(CSRF_HEADER, "his-desktop")
                    .header(TENANT_HEADER, "11111111-1111-4111-8111-111111111111")
                    .header(SUBJECT_HEADER, "user:spoofed_admin")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"shift_id":"shift-ms1","duration_hours":8}"#))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(unauth_shift.status(), StatusCode::UNAUTHORIZED);

        // Establish a genuine session via PKCE verification.
        let pkce_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/session/verify-pkce")
                    .header(CSRF_HEADER, "his-desktop")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"code_verifier":"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk","expected_challenge":"E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM","tenant_id":"11111111-1111-4111-8111-111111111111","subject_user_id":"user:nurse_a"}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(pkce_resp.status(), StatusCode::OK);
        let sid_cookie = pkce_resp
            .headers()
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .expect("sid cookie")
            .to_owned();

        // Even with a valid cookie, forging x-openfga-can-toggle: true must be stripped and denied (403).
        let forged_admin = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/admin/modules/philhealth.ecews/rollout")
                    .header(CSRF_HEADER, "his-desktop")
                    .header(header::COOKIE, &sid_cookie)
                    .header("x-openfga-can-toggle", "true")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"target_state":"PILOT"}"#))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(forged_admin.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn sign_in_validates_duration_and_uses_openfga_capabilities() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let srv = tokio::spawn(async move {
            // 1 write + 4 capability checks -> all capability checks return allowed: false.
            for _ in 0..5 {
                let (mut sock, _) = listener.accept().await.expect("accept");
                let mut buf = vec![0u8; 4096];
                let n = tokio::io::AsyncReadExt::read(&mut sock, &mut buf)
                    .await
                    .expect("read");
                let req = String::from_utf8_lossy(&buf[..n]);
                let body = if req.contains("/write") {
                    "{}"
                } else {
                    r#"{"allowed":false}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                tokio::io::AsyncWriteExt::write_all(&mut sock, resp.as_bytes())
                    .await
                    .expect("write");
            }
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
        let app = build_router(BffState::new(Arc::new(client)));

        let pkce = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/session/verify-pkce")
                    .header(CSRF_HEADER, "his-desktop")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"code_verifier":"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk","expected_challenge":"E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM","tenant_id":"11111111-1111-4111-8111-111111111111","subject_user_id":"user:outsider"}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        let cookie = pkce
            .headers()
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .expect("cookie")
            .to_owned();

        let bad_dur = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/shifts/sign-in")
                    .header(CSRF_HEADER, "his-desktop")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"shift_id":"shift-ms1","duration_hours":99}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(bad_dur.status(), StatusCode::BAD_REQUEST);

        let denied_sign_in = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/shifts/sign-in")
                    .header(CSRF_HEADER, "his-desktop")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"shift_id":"shift-ms1","duration_hours":8}"#))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(denied_sign_in.status(), StatusCode::OK);
        let body = axum::body::to_bytes(denied_sign_in.into_body(), 4096)
            .await
            .expect("bytes");
        let v: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(v["capabilities"]["can_view"], false);
        assert_eq!(v["capabilities"]["can_edit"], false);
        srv.await.expect("srv");
    }

    #[tokio::test]
    async fn cors_allows_only_configured_tauri_and_dev_origins() {
        let app = test_router();
        let allowed = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .header(header::ORIGIN, "http://localhost:1420")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(
            allowed
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .and_then(|v| v.to_str().ok()),
            Some("http://localhost:1420")
        );

        let evil = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .header(header::ORIGIN, "https://evil.example")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert!(
            evil.headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .is_none()
        );
    }
}
