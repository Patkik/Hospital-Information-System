#![forbid(unsafe_code)]
//! Single deployable binary entrypoint for the HIS Evolutionary Modular Monolith (`his-server`).

use std::{net::SocketAddr, sync::Arc};

use anyhow::Context;
use his_bff::{
    domain::SessionCookiePolicy,
    infrastructure::FailClosedOpenFgaClient,
    web::{BffState, build_router},
};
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

    let state = BffState {
        authz: Arc::new(FailClosedOpenFgaClient),
    };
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
