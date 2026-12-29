use std::{env, path::PathBuf};

use tokio::{net::TcpListener, signal};
use tracing_subscriber::EnvFilter;
use watergate::{
    api,
    cache::{
        exact::check_redis_available,
        semantic::{SemanticCache, DEFAULT_TTL_SECONDS},
    },
    config::Config,
    embedding::{Embedder, FastEmbedAdapter},
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let config_path =
        PathBuf::from(env::var("GATEWAY_CONFIG").unwrap_or_else(|_| "config.yaml".into()));
    let config = Config::load(&config_path)?;

    check_redis_available(&config.redis.url).await?;
    tracing::info!("redis is reachable");

    let embedder = FastEmbedAdapter::new(config.embedding.model, config.embedding.threads)?;
    tracing::info!(dimensions = embedder.dimensions(), "embedding model loaded");

    let semantic = SemanticCache::new(
        &config.semantic_cache.qdrant_url,
        &config.semantic_cache.collection,
        DEFAULT_TTL_SECONDS,
    )?;
    semantic
        .ensure_collection(embedder.dimensions() as u64)
        .await?;
    tracing::info!(collection = %config.semantic_cache.collection, "qdrant collection ready");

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
