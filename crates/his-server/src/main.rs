#![forbid(unsafe_code)]
//! Single deployable binary entrypoint for the HIS Evolutionary Modular Monolith (`his-server`).

use std::{net::SocketAddr, sync::Arc, time::Duration};

use anyhow::Context;
use his_bff::{
    domain::{AuthzClient, SessionCookiePolicy},
    infrastructure::{FailClosedOpenFgaClient, HttpOpenFgaClient, OpenFgaConfig},
    web::{BffState, build_router},
};
use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::{EnvFilter, fmt};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    fmt()
        .json()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    SessionCookiePolicy::hardened()
        .validate()
        .context("BFF session cookie policy failed zero-trust startup validation")?;

    let bind_addr: SocketAddr = std::env::var("HIS_BFF_BIND_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:8088".to_owned())
        .parse()
        .context("invalid HIS_BFF_BIND_ADDR socket address")?;

    let pg_pool = match std::env::var("DATABASE_URL") {
        Ok(url) if !url.trim().is_empty() => {
            let pool = PgPoolOptions::new()
                .max_connections(16)
                .connect_lazy(url.trim())
                .context("invalid DATABASE_URL for TenantTx PostgreSQL pool")?;
            tracing::info!("configured lazy TenantTx PostgreSQL connection pool");
            Some(pool)
        }
        _ => {
            tracing::warn!("DATABASE_URL not set; clinical DB writes remain fail-closed");
            None
        }
    };

    let authz: Arc<dyn AuthzClient> = match (
        std::env::var("OPENFGA_API_URL").ok(),
        std::env::var("OPENFGA_STORE_ID").ok(),
    ) {
        (Some(api_url), Some(store_id))
            if !api_url.trim().is_empty() && !store_id.trim().is_empty() =>
        {
            let cfg = OpenFgaConfig {
                api_url,
                store_id,
                authorization_model_id: std::env::var("OPENFGA_MODEL_ID")
                    .ok()
                    .filter(|s| !s.trim().is_empty()),
            };
            let client = HttpOpenFgaClient::new(cfg, Duration::from_secs(3))
                .context("failed to initialize HttpOpenFgaClient")?;
            tracing::info!("configured live HttpOpenFgaClient");
            Arc::new(client)
        }
        _ => {
            tracing::warn!(
                "OPENFGA_API_URL / OPENFGA_STORE_ID not set; using FailClosedOpenFgaClient"
            );
            Arc::new(FailClosedOpenFgaClient)
        }
    };

    let mut state = BffState::new(authz).with_pg_pool(pg_pool);
    if let Ok(raw_origins) = std::env::var("HIS_ALLOWED_ORIGINS") {
        let parsed: Vec<String> = raw_origins
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if !parsed.is_empty() {
            state = state.with_allowed_origins(parsed);
        }
    }
    let app = build_router(state);

    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .with_context(|| format!("failed to bind his-server listener on {bind_addr}"))?;

    tracing::info!(%bind_addr, "starting HIS modular monolith server");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("his-server terminated unexpectedly")?;

    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("received shutdown signal, draining his-server");
}
