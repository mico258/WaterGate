use std::{env, path::PathBuf};

use watergate::{api, config};

use tokio::{net::TcpListener, signal};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let config_path =
        PathBuf::from(env::var("GATEWAY_CONFIG").unwrap_or_else(|_| "config.yaml".into()));
    let config = config::Config::load(&config_path)?;

    let listener = TcpListener::bind(&config.server.bind).await?;
    tracing::info!(addr = %config.server.bind, "gateway listening");

    axum::serve(listener, api::router())
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("gateway stopped");
    Ok(())
}

async fn shutdown_signal() {
    if let Err(error) = signal::ctrl_c().await {
        tracing::error!(%error, "failed to listen for shutdown signal");
    }
}
