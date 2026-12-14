//! Epic-aligned FHIR R4 (US Core v6.1.0+), CDS Hooks, Bulk `$export`, and FHIRcast handlers.

use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
};

use anyhow::Context;
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

use crate::{
    domain::{
        BulkExportRequest, CdsHooksCard, CdsHooksRequest, CdsHooksSuggestion, FhirBundle,
        FhirCastNotification, InteropDomainError, TenantId, is_supported_fhir_resource,
        smart_scope_allows,
    },
    web::{AppError, TENANT_HEADER},
};

const SMART_SCOPE_HEADER: &str = "x-smart-scope";

#[derive(Clone, Default)]
struct FhirRouterState {
    export_jobs: Arc<RwLock<HashMap<String, BulkExportStarted>>>,
    fhircast_latest: Arc<RwLock<HashMap<String, FhirCastNotification>>>,
    fhircast_history: Arc<RwLock<Vec<FhirCastNotification>>>,
}

/// Mounts typed FHIR R4, CDS Hooks, Bulk `$export`, and FHIRcast routes onto `his-interop`.
pub fn fhir_router() -> Router {
    let state = FhirRouterState::default();
    Router::new()
        .route("/fhir/Group/{id}/$export", get(bulk_export_group))
        .route("/fhir/$export-poll/{job_id}", get(poll_bulk_export))
        .route(
            "/fhir/{resource_type}",
            get(search_fhir_resources).post(create_fhir_resource),
        )
        .route("/fhir/{resource_type}/{id}", get(read_fhir_resource))
        .route("/cds-services", get(cds_services_discovery))
        .route("/cds-services/{hook_id}", post(cds_service_invoke))
        .route("/fhircast/hub", post(fhircast_publish))
        .route("/fhircast/hub/{topic}", get(fhircast_topic_state))
        .with_state(state)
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

fn enforce_smart_scope(
    headers: &HeaderMap,
    resource_type: &str,
    interaction: char,
    filter_query: Option<&str>,
) -> Result<(), AppError> {
    let Some(raw) = headers
        .get(SMART_SCOPE_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
    else {
        return Err(anyhow::Error::new(InteropDomainError::SmartScopeDenied)
            .context("SMART v2.2.0 x-smart-scope header is required")
            .into());
    };
    if !smart_scope_allows(raw, resource_type, interaction, filter_query) {
        return Err(anyhow::Error::new(InteropDomainError::SmartScopeDenied)
            .context("SMART v2.2.0 granted scopes omit requested resource interaction")
            .into());
    }
    Ok(())
}

fn us_core_profile_for(resource_type: &str, category: Option<&str>) -> &'static str {
    match resource_type {
        "Patient" => "http://hl7.org/fhir/us/core/StructureDefinition/us-core-patient",
        "Encounter" => "http://hl7.org/fhir/us/core/StructureDefinition/us-core-encounter",
        "Condition" => {
            "http://hl7.org/fhir/us/core/StructureDefinition/us-core-condition-problems-health-concerns"
        }
        "Observation" => match category {
            Some("vital-signs") => {
                "http://hl7.org/fhir/us/core/StructureDefinition/us-core-vital-signs"
            }
            _ => {
                "http://hl7.org/fhir/us/core/StructureDefinition/us-core-observation-clinical-result"
            }
        },
        "MedicationRequest" => {
            "http://hl7.org/fhir/us/core/StructureDefinition/us-core-medicationrequest"
        }
        "MedicationAdministration" => {
            "http://hl7.org/fhir/R4/StructureDefinition/MedicationAdministration"
        }
        "AllergyIntolerance" => {
            "http://hl7.org/fhir/us/core/StructureDefinition/us-core-allergyintolerance"
        }
        "DiagnosticReport" => {
            "http://hl7.org/fhir/us/core/StructureDefinition/us-core-diagnosticreport-lab"
        }
        "DocumentReference" => {
            "http://hl7.org/fhir/us/core/StructureDefinition/us-core-documentreference"
        }
        "Specimen" => "http://hl7.org/fhir/us/core/StructureDefinition/us-core-specimen",
        "Device" => "http://hl7.org/fhir/us/core/StructureDefinition/us-core-implantable-device",
        _ => "http://hl7.org/fhir/R4/StructureDefinition/DomainResource",
    }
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

    let filter = query.category.as_ref().map(|cat| format!("category={cat}"));
    enforce_smart_scope(&headers, &resource_type, 's', filter.as_deref())?;
    let profile = us_core_profile_for(&resource_type, query.category.as_deref());

    let sample_entry = serde_json::json!({
        "resource": {
            "resourceType": resource_type,
            "id": format!("sample-{}", resource_type.to_lowercase()),
            "meta": {
                "profile": [profile],
                "tag": [{"code": format!("tenant:{tenant_id}")}]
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

async fn create_fhir_resource(
    headers: HeaderMap,
    Path(resource_type): Path<String>,
    Json(mut payload): Json<serde_json::Value>,
) -> Result<Response, AppError> {
    let tenant_id = require_tenant(&headers)?;
    if !is_supported_fhir_resource(&resource_type) {
        return Err(
            anyhow::Error::new(InteropDomainError::UnsupportedFhirResource)
                .context("requested FHIR resource type is not supported")
                .into(),
        );
    }
    enforce_smart_scope(&headers, &resource_type, 'c', None)?;

    let created_id = uuid::Uuid::new_v4().to_string();
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            "resourceType".to_owned(),
            serde_json::Value::String(resource_type.clone()),
        );
        obj.insert("id".to_owned(), serde_json::Value::String(created_id));
        obj.insert(
            "meta".to_owned(),
            serde_json::json!({
                "profile": [us_core_profile_for(&resource_type, None)],
                "tag": [{"code": format!("tenant:{tenant_id}")}]
            }),
        );
    }

    let mut resp = (StatusCode::CREATED, Json(payload)).into_response();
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
    let tenant_id = require_tenant(&headers)?;
    if !is_supported_fhir_resource(&resource_type) {
        return Err(
            anyhow::Error::new(InteropDomainError::UnsupportedFhirResource)
                .context("requested FHIR resource type is not supported")
                .into(),
        );
    }
    validate_logical_id(&id)?;
    enforce_smart_scope(&headers, &resource_type, 'r', None)?;

    let payload = serde_json::json!({
        "resourceType": resource_type,
        "id": id,
        "meta": {
            "profile": [us_core_profile_for(&resource_type, None)],
            "tag": [{"code": format!("tenant:{tenant_id}")}]
        },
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

const CDS_SERVICES: &[(&str, &str)] = &[
    ("his-sepsis-patient-view", "patient-view"),
    ("his-med-order-select", "order-select"),
    ("his-epcs-order-sign", "order-sign"),
];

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
) -> Result<Response, AppError> {
    let _tenant_id = require_tenant(&headers)?;
    let Some((_, expected_hook)) = CDS_SERVICES.iter().find(|(id, _)| *id == hook_id) else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    if req.hook_instance.trim().is_empty() || req.hook.trim() != *expected_hook {
        return Err(
            anyhow::Error::new(InteropDomainError::InvalidFhirResourceId)
                .context("CDS Hooks hook name and non-empty hookInstance must match service")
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
    })
    .into_response())
}

#[derive(Debug, Clone, Serialize)]
struct BulkExportStarted {
    job_id: String,
    group_id: String,
    output_format: &'static str,
    status: &'static str,
}

async fn bulk_export_group(
    State(state): State<FhirRouterState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let _tenant_id = require_tenant(&headers)?;
    validate_logical_id(&id)?;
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
    let job = BulkExportStarted {
        job_id: job_id.clone(),
        group_id: export_req.group_id,
        output_format: export_req.output_format,
        status: "in-progress",
    };
    if let Ok(mut guard) = state.export_jobs.write() {
        guard.insert(job_id.clone(), job.clone());
    }

    let content_loc = format!("/api/v1/interop/fhir/$export-poll/{job_id}");
    let mut resp = (StatusCode::ACCEPTED, Json(job)).into_response();
    if let Ok(val) = HeaderValue::from_str(&content_loc) {
        resp.headers_mut().insert(header::CONTENT_LOCATION, val);
    }
    Ok(resp)
}

async fn poll_bulk_export(
    State(state): State<FhirRouterState>,
    headers: HeaderMap,
    Path(job_id): Path<String>,
) -> Result<Response, AppError> {
    let _tenant_id = require_tenant(&headers)?;
    validate_logical_id(&job_id)?;
    let job = state
        .export_jobs
        .read()
        .ok()
        .and_then(|guard| guard.get(&job_id).cloned());
    let Some(job) = job else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    Ok(Json(serde_json::json!({
        "job_id": job.job_id,
        "group_id": job.group_id,
        "requiresAccessToken": true,
        "output": [
            {"type": "Patient", "url": format!("/api/v1/interop/fhir/Patient?group={}", job.group_id)},
            {"type": "Observation", "url": format!("/api/v1/interop/fhir/Observation?group={}", job.group_id)}
        ]
    }))
    .into_response())
}

#[derive(Debug, Serialize)]
struct FhirCastPublishAck {
    accepted: bool,
    topic: String,
    context_resource_id: String,
}

async fn fhircast_publish(
    State(state): State<FhirRouterState>,
    headers: HeaderMap,
    Json(notification): Json<FhirCastNotification>,
) -> Result<Json<FhirCastPublishAck>, AppError> {
    let _tenant_id = require_tenant(&headers)?;
    validate_logical_id(&notification.topic)?;
    validate_logical_id(&notification.context_resource_id)?;

    if let Ok(mut guard) = state.fhircast_latest.write() {
        guard.insert(notification.topic.clone(), notification.clone());
    }
    if let Ok(mut hist) = state.fhircast_history.write() {
        hist.push(notification.clone());
    }

    Ok(Json(FhirCastPublishAck {
        accepted: true,
        topic: notification.topic,
        context_resource_id: notification.context_resource_id,
    }))
}

async fn fhircast_topic_state(
    State(state): State<FhirRouterState>,
    headers: HeaderMap,
    Path(topic): Path<String>,
) -> Result<Response, AppError> {
    let _tenant_id = require_tenant(&headers)?;
    validate_logical_id(&topic)?;
    let current = state
        .fhircast_latest
        .read()
        .ok()
        .and_then(|guard| guard.get(&topic).cloned());
    match current {
        Some(ev) => Ok(Json(ev).into_response()),
        None => Ok(StatusCode::NOT_FOUND.into_response()),
    }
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
            .clone()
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
        let loc = accepted
            .headers()
            .get(header::CONTENT_LOCATION)
            .and_then(|v| v.to_str().ok())
            .expect("Content-Location header")
            .to_owned();
        let poll_uri = loc.strip_prefix("/api/v1/interop").unwrap_or(&loc);
        let polled = app
            .oneshot(
                Request::builder()
                    .uri(poll_uri)
                    .header("x-tenant-id", "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(polled.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn fhir_semantic_scopes_create_cds_validation_and_fhircast_work() {
        let app = router();

        let no_scope = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/fhir/Observation?category=vital-signs")
                    .header("x-tenant-id", "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(no_scope.status(), StatusCode::FORBIDDEN);

        let wildcard_scope = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/fhir/Observation?category=vital-signs")
                    .header("x-tenant-id", "11111111-1111-4111-8111-111111111111")
                    .header("x-smart-scope", "patient/*.rs")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(wildcard_scope.status(), StatusCode::OK);
        let body = axum::body::to_bytes(wildcard_scope.into_body(), 8192)
            .await
            .expect("bytes");
        let parsed: serde_json::Value = serde_json::from_slice(&body).expect("json");
        let profile = parsed["entry"][0]["resource"]["meta"]["profile"][0]
            .as_str()
            .unwrap_or_default();
        assert!(profile.contains("observation") || profile.contains("vital-signs"));

        let created = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/fhir/Observation")
                    .header("x-tenant-id", "11111111-1111-4111-8111-111111111111")
                    .header("x-smart-scope", "patient/Observation.cruds")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"code":"8867-4","value":72}"#))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(created.status(), StatusCode::CREATED);

        let unknown_hook = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/cds-services/unknown-hook")
                    .header("x-tenant-id", "11111111-1111-4111-8111-111111111111")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"hook":"patient-view","hookInstance":"i1","context":{}}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(unknown_hook.status(), StatusCode::NOT_FOUND);

        let pub_cast = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/fhircast/hub")
                    .header("x-tenant-id", "11111111-1111-4111-8111-111111111111")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"topic":"nurse-station-1","event":"PatientOpen","context_resource_id":"pt-101"}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(pub_cast.status(), StatusCode::OK);

        let get_cast = app
            .oneshot(
                Request::builder()
                    .uri("/fhircast/hub/nurse-station-1")
                    .header("x-tenant-id", "11111111-1111-4111-8111-111111111111")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(get_cast.status(), StatusCode::OK);
    }
}
