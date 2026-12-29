use std::{fs, path::Path};

use anyhow::Context;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Config {
    pub server: ServerConfig,
    pub embedding: EmbeddingConfig,
    pub semantic_cache: SemanticCacheConfig,
    pub redis: RedisConfig,
    pub database: DatabaseConfig,
}

#[derive(Debug, Deserialize)]
pub struct ServerConfig {
    pub bind: String,
}

#[derive(Debug, Deserialize)]
pub struct EmbeddingConfig {
    pub model: ModelName,
    pub threads: usize,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
pub enum ModelName {
    #[serde(rename = "bge-small-en-v1.5")]
    BgeSmallEnV15,
    #[serde(rename = "nomic-embed-text-v1.5")]
    NomicEmbedTextV15,
}

#[derive(Debug, Deserialize)]
pub struct DatabaseConfig {
    pub url_env: String,
}

#[derive(Debug, Deserialize)]
pub struct RedisConfig {
    pub url: String,
}

#[derive(Debug, Deserialize)]
pub struct SemanticCacheConfig {
    pub qdrant_url: String,
    pub collection: String,
}

impl Config {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read config file {}", path.display()))?;
        serde_yaml_ng::from_str(&raw).context("failed to parse config file")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL_CONFIG: &str = "server:\n  bind: 127.0.0.1:8080\nembedding:\n  model: bge-small-en-v1.5\n  threads: 2\nsemantic_cache:\n  qdrant_url: http://127.0.0.1:6334\n  collection: watergate_semantic\nredis:\n  url: redis://127.0.0.1:6379\ndatabase:\n  url_env: DATABASE_URL\n";

    #[test]
    fn parses_full_config() {
        let config: Config = serde_yaml_ng::from_str(FULL_CONFIG).unwrap();

        assert_eq!(config.server.bind, "127.0.0.1:8080");
        assert_eq!(config.embedding.model, ModelName::BgeSmallEnV15);
        assert_eq!(config.embedding.threads, 2);
        assert_eq!(config.semantic_cache.collection, "watergate_semantic");
        assert_eq!(config.redis.url, "redis://127.0.0.1:6379");
        assert_eq!(config.database.url_env, "DATABASE_URL");
    }

    #[test]
    fn parses_nomic_model_name() {
        let yaml = FULL_CONFIG.replace("bge-small-en-v1.5", "nomic-embed-text-v1.5");
        let config: Config = serde_yaml_ng::from_str(&yaml).unwrap();

        assert_eq!(config.embedding.model, ModelName::NomicEmbedTextV15);
    }

    #[test]
    fn rejects_unknown_model_name() {
        let yaml = FULL_CONFIG.replace("bge-small-en-v1.5", "unknown-model");

        assert!(serde_yaml_ng::from_str::<Config>(&yaml).is_err());
    }

    #[test]
    fn rejects_config_without_server_section() {
        assert!(serde_yaml_ng::from_str::<Config>("other: value\n").is_err());
    }
}
