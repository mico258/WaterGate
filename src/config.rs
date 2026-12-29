use std::{fs, path::Path};

use anyhow::Context;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Config {
    pub server: ServerConfig,
}

#[derive(Debug, Deserialize)]
pub struct ServerConfig {
    pub bind: String,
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

    #[test]
    fn parses_server_bind_address() {
        let config: Config = serde_yaml_ng::from_str("server:\n  bind: 127.0.0.1:8080\n").unwrap();

        assert_eq!(config.server.bind, "127.0.0.1:8080");
    }

    #[test]
    fn rejects_config_without_server_section() {
        assert!(serde_yaml_ng::from_str::<Config>("other: value\n").is_err());
    }
}
