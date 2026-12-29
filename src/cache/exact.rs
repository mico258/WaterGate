use std::collections::BTreeMap;

use redis::{aio::ConnectionManager, AsyncCommands, SetExpiry, SetOptions};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy)]
pub struct Prompt<'a> {
    pub tenant_id: &'a str,
    pub model: &'a str,
    pub temperature: f64,
    pub messages: &'a Value,
}

impl Prompt<'_> {
    pub fn key(&self) -> String {
        let body = canonicalize(&json!({
            "tenant_id": self.tenant_id,
            "model": self.model,
            "temperature": self.temperature,
            "messages": self.messages,
        }));
        let bytes = serde_json::to_vec(&body).expect("a JSON value always serializes");
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    pub fn point_id(&self) -> u64 {
        let key = self.key();
        u64::from_str_radix(&key[..16], 16).expect("a SHA-256 hex prefix parses as u64")
    }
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

impl ExactCache {
    pub async fn connect(url: &str, ttl_seconds: u64) -> anyhow::Result<Self> {
        let connection = redis::Client::open(url)?.get_connection_manager().await?;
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

    fn prompt<'a>(messages: &'a Value) -> Prompt<'a> {
        Prompt {
            tenant_id: "tenant-a",
            model: "model-a",
            temperature: 0.0,
            messages,
        }
    }

    #[test]
    fn key_ignores_object_key_order() {
        let ordered = json!([{ "role": "user", "content": "hello" }]);
        let reordered = json!([{ "content": "hello", "role": "user" }]);

        assert_eq!(prompt(&ordered).key(), prompt(&reordered).key());
    }

    #[test]
    fn key_changes_with_each_scope_field() {
        let messages = messages();
        let base = prompt(&messages);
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

        assert_ne!(prompt(&messages).key(), prompt(&other_messages).key());
    }
}
