use std::{collections::BTreeMap, time::Duration};

use redis::{
    aio::ConnectionManager, aio::ConnectionManagerConfig, AsyncCommands, SetExpiry, SetOptions,
};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

const REDIS_RESPONSE_TIMEOUT: Duration = Duration::from_millis(50);
const REDIS_CONNECTION_TIMEOUT: Duration = Duration::from_millis(100);

#[derive(Clone, Copy)]
pub struct Prompt<'a> {
    pub tenant_id: &'a str,
    pub model: &'a str,
    pub temperature: f64,
    pub messages: &'a Value,
    pub options: &'a Value,
}

impl Prompt<'_> {
    pub fn key(&self) -> String {
        sha256_hex(&json!({
            "tenant_id": self.tenant_id,
            "model": self.model,
            "temperature": self.temperature,
            "messages": self.messages,
            "options": self.options,
        }))
    }

    pub fn options_hash(&self) -> String {
        sha256_hex(self.options)
    }

    pub fn point_id(&self) -> u64 {
        let key = self.key();
        u64::from_str_radix(&key[..16], 16).expect("a SHA-256 hex prefix parses as u64")
    }
}

fn sha256_hex(value: &Value) -> String {
    let bytes = serde_json::to_vec(&canonicalize(value)).expect("a JSON value always serializes");
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn canonicalize(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<_, _> = map
                .iter()
                .map(|(key, value)| (key.clone(), canonicalize(value)))
                .collect();
            Value::Object(sorted.into_iter().collect::<Map<_, _>>())
        }
        Value::Array(items) => Value::Array(items.iter().map(canonicalize).collect()),
        other => other.clone(),
    }
}

pub struct ExactCache {
    connection: ConnectionManager,
    ttl_seconds: u64,
}

pub async fn check_redis_available(url: &str) -> anyhow::Result<()> {
    let client = redis::Client::open(url)?;
    let mut connection = client.get_multiplexed_async_connection().await?;
    let reply: String = redis::cmd("PING").query_async(&mut connection).await?;
    anyhow::ensure!(reply == "PONG", "redis answered PING with {reply}");
    Ok(())
}

impl ExactCache {
    pub fn connect(url: &str, ttl_seconds: u64) -> anyhow::Result<Self> {
        let config = ConnectionManagerConfig::new()
            .set_number_of_retries(1)
            .set_response_timeout(Some(REDIS_RESPONSE_TIMEOUT))
            .set_connection_timeout(Some(REDIS_CONNECTION_TIMEOUT));
        let connection = redis::Client::open(url)?.get_connection_manager_lazy(config)?;
        Ok(Self {
            connection,
            ttl_seconds,
        })
    }

    pub async fn get(&self, prompt: &Prompt<'_>) -> anyhow::Result<Option<String>> {
        let mut connection = self.connection.clone();
        Ok(connection.get(redis_key(prompt)).await?)
    }

    pub async fn set(&self, prompt: &Prompt<'_>, response: &str) -> anyhow::Result<()> {
        let mut connection = self.connection.clone();
        let options = SetOptions::default().with_expiration(SetExpiry::EX(self.ttl_seconds));
        connection
            .set_options::<_, _, ()>(redis_key(prompt), response, options)
            .await?;
        Ok(())
    }
}

fn redis_key(prompt: &Prompt<'_>) -> String {
    format!("watergate:l1:{}", prompt.key())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn messages() -> Value {
        json!([{ "role": "user", "content": "hello" }])
    }

    fn options() -> Value {
        json!({ "max_tokens": 100, "top_p": 0.9 })
    }

    fn prompt<'a>(messages: &'a Value, options: &'a Value) -> Prompt<'a> {
        Prompt {
            tenant_id: "tenant-a",
            model: "model-a",
            temperature: 0.0,
            messages,
            options,
        }
    }

    #[test]
    fn key_ignores_object_key_order() {
        let ordered = json!([{ "role": "user", "content": "hello" }]);
        let reordered = json!([{ "content": "hello", "role": "user" }]);
        let options = options();

        assert_eq!(
            prompt(&ordered, &options).key(),
            prompt(&reordered, &options).key()
        );
    }

    #[test]
    fn key_changes_with_each_scope_field() {
        let messages = messages();
        let options = options();
        let base = prompt(&messages, &options);
        let other_tenant = Prompt {
            tenant_id: "tenant-b",
            ..base
        };
        let other_model = Prompt {
            model: "model-b",
            ..base
        };
        let other_temperature = Prompt {
            temperature: 0.5,
            ..base
        };

        assert_ne!(base.key(), other_tenant.key());
        assert_ne!(base.key(), other_model.key());
        assert_ne!(base.key(), other_temperature.key());
    }

    #[test]
    fn key_changes_with_messages() {
        let messages = messages();
        let other_messages = json!([{ "role": "user", "content": "goodbye" }]);
        let options = options();

        assert_ne!(
            prompt(&messages, &options).key(),
            prompt(&other_messages, &options).key()
        );
    }

    #[test]
    fn key_changes_with_output_affecting_options() {
        let messages = messages();
        let options = options();
        let other_options = json!({ "max_tokens": 200, "top_p": 0.9 });

        assert_ne!(
            prompt(&messages, &options).key(),
            prompt(&messages, &other_options).key()
        );
    }

    #[test]
    fn options_hash_ignores_object_key_order() {
        let messages = messages();
        let ordered = json!({ "max_tokens": 100, "top_p": 0.9 });
        let reordered = json!({ "top_p": 0.9, "max_tokens": 100 });

        assert_eq!(
            prompt(&messages, &ordered).options_hash(),
            prompt(&messages, &reordered).options_hash()
        );
    }
}
