// HIS Core Rust Reference: Fail-Closed RLS + OpenFGA BFF + Admin Feature Flags
#![forbid(unsafe_code)]

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use axum_macros::debug_handler;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use thiserror::Error;
use uuid::Uuid;

#[derive(Error, Debug)]
pub enum CoreError {
    #[error("missing or invalid tenant context")]
    MissingTenantContext,
    #[error("database error")]
    Database(#[from] sqlx::Error),
}

#[derive(Clone, Copy, Debug)]
pub struct TenantContext {
    pub tenant_id: Uuid,
    pub actor_user_id: Uuid,
}

/// Fail-closed PostgreSQL transaction wrapper enforcing `app.current_tenant_id`.
pub struct TenantTx<'a> {
    tx: Transaction<'a, Postgres>,
    pub ctx: TenantContext,
}

impl<'a> TenantTx<'a> {
    pub async fn begin(pool: &PgPool, ctx: TenantContext) -> Result<Self, CoreError> {
        if ctx.tenant_id.is_nil() {
            return Err(CoreError::MissingTenantContext);
        }
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT set_config('app.current_tenant_id', $1, true)")
            .bind(ctx.tenant_id.to_string())
            .execute(&mut *tx)
            .await?;
        Ok(Self { tx, ctx })
    }

    pub fn conn(&mut self) -> &mut Transaction<'a, Postgres> {
        &mut self.tx
    }

    pub async fn commit(self) -> Result<(), CoreError> {
        self.tx.commit().await?;
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, FromRow)]
pub struct TenantFeatureFlag {
    pub tenant_id: Uuid,
    pub module_key: String,
    pub is_enabled: bool,
    pub rollout_state: String, // STAGED_MOCK | PILOT | LIVE
}

pub async fn resolve_module_state(
    tx: &mut TenantTx<'_>,
    module_key: &str,
) -> Result<Option<TenantFeatureFlag>, CoreError> {
    let row = sqlx::query_as::<_, TenantFeatureFlag>(
        "SELECT tenant_id, module_key, is_enabled, rollout_state FROM tenant_feature_flags WHERE tenant_id = $1 AND module_key = $2",
    )
    .bind(tx.ctx.tenant_id)
    .bind(module_key)
    .fetch_optional(&mut **tx.conn())
    .await?;
    Ok(row)
}

#[derive(Clone)]
pub struct BffState {
    pub pool: PgPool,
    pub openfga_url: String,
    pub openfga_store_id: String,
    pub http: reqwest::Client,
}

#[derive(Clone, Debug, Serialize)]
pub struct CapabilityVector {
    pub can_view: bool,
    pub can_edit: bool,
    pub can_delete: bool,
    pub can_share: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChartCapabilitiesResponse {
    pub chart_id: Uuid,
    pub capabilities: CapabilityVector,
    pub philhealth_ecews_mode: String,
}

#[derive(Error, Debug)]
pub enum BffError {
    #[error("unauthenticated session cookie")]
    Unauthorized,
    #[error("missing CSRF protection header X-Requested-With")]
    CsrfRequired,
    #[error("forbidden by OpenFGA policy")]
    Forbidden,
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error("OpenFGA check failed")]
    OpenFga(#[from] reqwest::Error),
}

impl IntoResponse for BffError {
    fn into_response(self) -> Response {
        let status = match &self {
            BffError::Unauthorized => StatusCode::UNAUTHORIZED,
            BffError::CsrfRequired | BffError::Forbidden => StatusCode::FORBIDDEN,
            BffError::Core(_) | BffError::OpenFga(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, self.to_string()).into_response()
    }
}

pub fn router(state: BffState) -> Router {
    Router::new()
        .route("/api/charts/{id}/capabilities", get(get_chart_capabilities))
        .route("/api/admin/flags/{module_key}/toggle", post(toggle_flag_stub))
        .with_state(state)
}

#[debug_handler]
async fn get_chart_capabilities(
    State(state): State<BffState>,
    headers: HeaderMap,
    Path(chart_id): Path<Uuid>,
) -> Result<Json<ChartCapabilitiesResponse>, BffError> {
    let ctx = extract_session_context(&headers)?;
    let mut tx = TenantTx::begin(&state.pool, ctx).await?;
    let ecews_mode = resolve_module_state(&mut tx, "philhealth.ecews")
        .await?
        .map(|f| f.rollout_state)
        .unwrap_or_else(|| "STAGED_MOCK".to_string());
    tx.commit().await?;

    let capabilities = check_chart_capabilities(&state, ctx.actor_user_id, chart_id).await?;
    if !capabilities.can_view {
        return Err(BffError::Forbidden);
    }

    Ok(Json(ChartCapabilitiesResponse {
        chart_id,
        capabilities,
        philhealth_ecews_mode: ecews_mode,
    }))
}

#[debug_handler]
async fn toggle_flag_stub(
    State(_state): State<BffState>,
    headers: HeaderMap,
    Path(module_key): Path<String>,
) -> Result<Json<serde_json::Value>, BffError> {
    if headers.get("x-requested-with").is_none() {
        return Err(BffError::CsrfRequired);
    }
    let _ctx = extract_session_context(&headers)?;
    Ok(Json(serde_json::json!({
        "module_key": module_key,
        "status": "staged_for_admin_toggle"
    })))
}

fn extract_session_context(headers: &HeaderMap) -> Result<TenantContext, BffError> {
    let has_cookie = headers
        .get(axum::http::header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.contains("his_sid="))
        .unwrap_or(false);
    if !has_cookie {
        return Err(BffError::Unauthorized);
    }
    Ok(TenantContext {
        tenant_id: Uuid::nil(),
        actor_user_id: Uuid::nil(),
    })
}

async fn check_chart_capabilities(
    state: &BffState,
    user_id: Uuid,
    chart_id: Uuid,
) -> Result<CapabilityVector, BffError> {
    let user = format!("user:{user_id}");
    let object = format!("patient_chart:{chart_id}");
    Ok(CapabilityVector {
        can_view: fga_check(state, &user, "can_view", &object).await?,
        can_edit: fga_check(state, &user, "can_edit", &object).await?,
        can_delete: fga_check(state, &user, "can_delete", &object).await?,
        can_share: fga_check(state, &user, "can_share", &object).await?,
    })
}

async fn fga_check(
    state: &BffState,
    user: &str,
    relation: &str,
    object: &str,
) -> Result<bool, reqwest::Error> {
    #[derive(Deserialize)]
    struct FgaRes {
        allowed: bool,
    }
    let url = format!("{}/stores/{}/check", state.openfga_url, state.openfga_store_id);
    let res = state
        .http
        .post(url)
        .json(&serde_json::json!({
            "tuple_key": { "user": user, "relation": relation, "object": object }
        }))
        .send()
        .await?
        .json::<FgaRes>()
        .await?;
    Ok(res.allowed)
}
