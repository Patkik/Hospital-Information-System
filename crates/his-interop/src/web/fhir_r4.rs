//! Epic-aligned FHIR R4 (US Core v6.1.0+), CDS Hooks, Bulk `$export`, and FHIRcast handlers.

use anyhow::Context;
use axum::{
    Json, Router,
    extract::{Path, Query},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

use crate::{
    domain::{
        BulkExportRequest, CdsHooksCard, CdsHooksRequest, CdsHooksSuggestion, FhirBundle,
        FhirCastNotification, InteropDomainError, TenantId, diff_granted_scopes,
        is_supported_fhir_resource,
    },
    web::{AppError, TENANT_HEADER},
};

const SMART_SCOPE_HEADER: &str = "x-smart-scope";

/// Mounts typed FHIR R4, CDS Hooks, Bulk `$export`, and FHIRcast routes onto `his-interop`.
pub fn fhir_router() -> Router {
    Router::new()
        .route("/fhir/Group/{id}/$export", get(bulk_export_group))
        .route("/fhir/{resource_type}", get(search_fhir_resources))
        .route("/fhir/{resource_type}/{id}", get(read_fhir_resource))
        .route("/cds-services", get(cds_services_discovery))
        .route("/cds-services/{hook_id}", post(cds_service_invoke))
        .route("/fhircast/hub", post(fhircast_publish))
}

fn require_tenant(headers: &HeaderMap) -> Result<TenantId, AppError> {
    let raw = headers
        .get(TENANT_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    TenantId::parse(raw)
        .context("failed to extract tenant context for FHIR/Interop endpoint")
        .map_err(AppError)
}

fn validate_logical_id(id: &str) -> Result<(), AppError> {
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
    Ok(())
}

fn enforce_optional_scope(headers: &HeaderMap, required_scope: &str) -> Result<(), AppError> {
    let Some(raw) = headers
        .get(SMART_SCOPE_HEADER)
        .and_then(|v| v.to_str().ok())
    else {
        return Ok(());
    };
    let diff = diff_granted_scopes(&[required_scope], raw);
    if !diff.downscoped_omitted.is_empty() {
        return Err(anyhow::Error::new(InteropDomainError::SmartScopeDenied)
            .context("SMART v2.2.0 granted scopes omit requested resource interaction")
            .into());
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct FhirSearchQuery {
    category: Option<String>,
    patient: Option<String>,
}

async fn search_fhir_resources(
    headers: HeaderMap,
    Path(resource_type): Path<String>,
    Query(query): Query<FhirSearchQuery>,
) -> Result<Response, AppError> {
    let tenant_id = require_tenant(&headers)?;
    if !is_supported_fhir_resource(&resource_type) {
        return Err(
            anyhow::Error::new(InteropDomainError::UnsupportedFhirResource)
                .context("requested FHIR resource type is not supported")
                .into(),
        );
    }

    let required = if let Some(ref cat) = query.category {
        format!("patient/{resource_type}.rs?category={cat}")
    } else {
        format!("patient/{resource_type}.rs")
    };
    enforce_optional_scope(&headers, &required)?;

    let sample_entry = serde_json::json!({
        "resource": {
            "resourceType": resource_type,
            "id": format!("sample-{}", resource_type.to_lowercase()),
            "meta": {
                "profile": ["http://hl7.org/fhir/us/core/StructureDefinition/us-core-patient"],
                "tag": [{"code": format!("tenant:{tenant_id:?}")}]
            },
            "category": query.category,
            "subject": query.patient.map(|p| serde_json::json!({"reference": format!("Patient/{p}")})),
        }
    });

    let bundle = FhirBundle {
        resource_type: "Bundle",
        bundle_type: "searchset",
        total: 1,
        entry: vec![sample_entry],
    };

    let mut resp = Json(bundle).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/fhir+json"),
    );
    Ok(resp)
}

async fn read_fhir_resource(
    headers: HeaderMap,
    Path((resource_type, id)): Path<(String, String)>,
) -> Result<Response, AppError> {
    let _tenant_id = require_tenant(&headers)?;
    if !is_supported_fhir_resource(&resource_type) {
        return Err(
            anyhow::Error::new(InteropDomainError::UnsupportedFhirResource)
                .context("requested FHIR resource type is not supported")
                .into(),
        );
    }
    validate_logical_id(&id)?;
    enforce_optional_scope(&headers, &format!("patient/{resource_type}.rs"))?;

    let payload = serde_json::json!({
        "resourceType": resource_type,
        "id": id,
        "careEverywhereFiltered": resource_type == "DocumentReference",
        "status": "active",
    });

    let mut resp = Json(payload).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/fhir+json"),
    );
    Ok(resp)
}

#[derive(Debug, Serialize)]
struct CdsServiceDescriptor {
    id: &'static str,
    hook: &'static str,
    title: &'static str,
    description: &'static str,
}

#[derive(Debug, Serialize)]
struct CdsDiscoveryDocument {
    services: Vec<CdsServiceDescriptor>,
}

async fn cds_services_discovery(
    headers: HeaderMap,
) -> Result<Json<CdsDiscoveryDocument>, AppError> {
    let _tenant_id = require_tenant(&headers)?;
    Ok(Json(CdsDiscoveryDocument {
        services: vec![
            CdsServiceDescriptor {
                id: "his-sepsis-patient-view",
                hook: "patient-view",
                title: "Sepsis OPA & Deterioration Index Check",
                description: "Evaluates active chart vitals and triggers single-action Sepsis Order Set.",
            },
            CdsServiceDescriptor {
                id: "his-med-order-select",
                hook: "order-select",
                title: "Penicillin Cross-Sensitivity & Renal Dose Check",
                description: "Checks patient allergy list before signing antimicrobial orders.",
            },
            CdsServiceDescriptor {
                id: "his-epcs-order-sign",
                hook: "order-sign",
                title: "EPCS & Diagnosis Pointer Completeness Gate",
                description: "Ensures push MFA and valid ICD-10 medical necessity links on order sign.",
            },
        ],
    }))
}

#[derive(Debug, Serialize)]
struct CdsHookResponse {
    cards: Vec<CdsHooksCard>,
}

async fn cds_service_invoke(
    headers: HeaderMap,
    Path(hook_id): Path<String>,
    Json(req): Json<CdsHooksRequest>,
) -> Result<Json<CdsHookResponse>, AppError> {
    let _tenant_id = require_tenant(&headers)?;
    if req.hook_instance.trim().is_empty() {
        return Err(
            anyhow::Error::new(InteropDomainError::InvalidFhirResourceId)
                .context("CDS Hooks hookInstance is required")
                .into(),
        );
    }

    let suggestion = CdsHooksSuggestion {
        label: format!("Apply single-action recommendation for {hook_id}"),
        actions: vec![format!("create-draft-order:{}:{}", req.hook, hook_id)],
    };
    suggestion
        .validate()
        .context("CDS Hooks suggestion must contain strictly one atomic action")?;

    Ok(Json(CdsHookResponse {
        cards: vec![CdsHooksCard {
            summary: format!("HIS Clinical Decision Support ({hook_id})"),
            indicator: "warning",
            suggestions: vec![suggestion],
        }],
    }))
}

#[derive(Debug, Serialize)]
struct BulkExportStarted {
    job_id: String,
    group_id: String,
    output_format: &'static str,
    status: &'static str,
}

async fn bulk_export_group(
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let _tenant_id = require_tenant(&headers)?;
    let prefer = headers
        .get("prefer")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !prefer.eq_ignore_ascii_case("respond-async") {
        return Err(
            anyhow::Error::new(InteropDomainError::InvalidBulkExportPrefer)
                .context("Bulk FHIR $export requires Prefer: respond-async")
                .into(),
        );
    }

    let export_req = BulkExportRequest::new(id).context("invalid Bulk $export Group ID")?;
    let job_id = uuid::Uuid::new_v4().to_string();
    let content_loc = format!("/api/v1/interop/fhir/$export-poll/{job_id}");

    let mut resp = (
        StatusCode::ACCEPTED,
        Json(BulkExportStarted {
            job_id,
            group_id: export_req.group_id,
            output_format: export_req.output_format,
            status: "in-progress",
        }),
    )
        .into_response();
    if let Ok(val) = HeaderValue::from_str(&content_loc) {
        resp.headers_mut().insert(header::CONTENT_LOCATION, val);
    }
    Ok(resp)
}

#[derive(Debug, Serialize)]
struct FhirCastPublishAck {
    accepted: bool,
    topic: String,
    context_resource_id: String,
}

async fn fhircast_publish(
    headers: HeaderMap,
    Json(notification): Json<FhirCastNotification>,
) -> Result<Json<FhirCastPublishAck>, AppError> {
    let _tenant_id = require_tenant(&headers)?;
    validate_logical_id(&notification.context_resource_id)?;

    Ok(Json(FhirCastPublishAck {
        accepted: true,
        topic: notification.topic,
        context_resource_id: notification.context_resource_id,
    }))
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use http::{Method, Request, StatusCode, header};
    use tower::ServiceExt;

    use crate::web::router;

    #[tokio::test]
    async fn fhir_r4_observation_rejects_missing_tenant_and_enforces_cruds_scope() {
        let app = router();
        let no_tenant = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/fhir/Observation?category=vital-signs")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(no_tenant.status(), StatusCode::BAD_REQUEST);

        let denied_scope = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/fhir/Observation?category=vital-signs")
                    .header("x-tenant-id", "11111111-1111-4111-8111-111111111111")
                    .header("x-smart-scope", "patient/Patient.rs")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(denied_scope.status(), StatusCode::FORBIDDEN);

        let ok = app
            .oneshot(
                Request::builder()
                    .uri("/fhir/Observation?category=vital-signs")
                    .header("x-tenant-id", "11111111-1111-4111-8111-111111111111")
                    .header(
                        "x-smart-scope",
                        "patient/Observation.rs?category=vital-signs",
                    )
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(ok.status(), StatusCode::OK);
        assert_eq!(
            ok.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/fhir+json")
        );
    }

    #[tokio::test]
    async fn cds_hooks_discovery_exposes_epic_patient_view_and_order_sign_services() {
        let app = router();
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/cds-services")
                    .header("x-tenant-id", "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(res.status(), StatusCode::OK);
        let body = axum::body::to_bytes(res.into_body(), 16 * 1024)
            .await
            .expect("bytes");
        let parsed: serde_json::Value = serde_json::from_slice(&body).expect("json");
        let hooks: Vec<&str> = parsed["services"]
            .as_array()
            .expect("services array")
            .iter()
            .filter_map(|s| s["hook"].as_str())
            .collect();
        assert!(hooks.contains(&"patient-view"));
        assert!(hooks.contains(&"order-sign"));

        let invoke = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/cds-services/his-sepsis-patient-view")
                    .header("x-tenant-id", "11111111-1111-4111-8111-111111111111")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"hook":"patient-view","hookInstance":"inst-1","context":{"patientId":"pt-101"}}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(invoke.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn bulk_export_requires_prefer_respond_async_header() {
        let app = router();
        let missing_prefer = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/fhir/Group/ward-1/$export")
                    .header("x-tenant-id", "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(missing_prefer.status(), StatusCode::BAD_REQUEST);

        let accepted = app
            .oneshot(
                Request::builder()
                    .uri("/fhir/Group/ward-1/$export")
                    .header("x-tenant-id", "11111111-1111-4111-8111-111111111111")
                    .header("prefer", "respond-async")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(accepted.status(), StatusCode::ACCEPTED);
        assert!(accepted.headers().contains_key(header::CONTENT_LOCATION));
    }
}
