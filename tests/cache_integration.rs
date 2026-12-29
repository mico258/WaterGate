use std::time::{SystemTime, UNIX_EPOCH};

use qdrant_client::Qdrant;
use serde_json::{json, Value};
use watergate::cache::{
    exact::{ExactCache, Prompt},
    semantic::{SemanticCache, DEFAULT_TTL_SECONDS},
};

fn redis_url() -> String {
    std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".into())
}

fn qdrant_url() -> String {
    std::env::var("QDRANT_URL").unwrap_or_else(|_| "http://127.0.0.1:6334".into())
}

fn unique_suffix() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after the Unix epoch")
        .as_nanos()
}

fn probe_messages() -> Value {
    json!([{ "role": "user", "content": format!("probe-{}", unique_suffix()) }])
}

#[tokio::test]
async fn l1_isolates_tenant_model_and_temperature() {
    let cache = ExactCache::connect(&redis_url(), 60)
        .await
        .expect("redis is reachable; run `docker compose up -d redis`");
    let messages = probe_messages();
    let base = Prompt {
        tenant_id: "tenant-a",
        model: "model-a",
        temperature: 0.0,
        messages: &messages,
    };

    cache
        .set(&base, "answer")
        .await
        .expect("redis accepts writes");

    assert_eq!(cache.get(&base).await.unwrap().as_deref(), Some("answer"));
    assert_eq!(
        cache
            .get(&Prompt {
                tenant_id: "tenant-b",
                ..base
            })
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        cache
            .get(&Prompt {
                model: "model-b",
                ..base
            })
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        cache
            .get(&Prompt {
                temperature: 0.5,
                ..base
            })
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn l2_returns_similar_prompt_only_within_scope() {
    let collection = format!("watergate_test_{}", unique_suffix());
    let cache = SemanticCache::new(&qdrant_url(), &collection, DEFAULT_TTL_SECONDS)
        .expect("qdrant url is valid");
    cache
        .ensure_collection(3)
        .await
        .expect("qdrant is reachable; run `docker compose up -d qdrant`");

    let messages = probe_messages();
    let stored = Prompt {
        tenant_id: "tenant-a",
        model: "model-a",
        temperature: 0.0,
        messages: &messages,
    };
    cache
        .insert(&stored, vec![1.0, 0.0, 0.0], "semantic-answer")
        .await
        .expect("qdrant accepts the point");

    let similar = vec![0.99, 0.01, 0.0];
    assert_eq!(
        cache
            .search(&stored, similar.clone(), 0.9)
            .await
            .unwrap()
            .as_deref(),
        Some("semantic-answer")
    );
    assert_eq!(
        cache
            .search(
                &Prompt {
                    tenant_id: "tenant-b",
                    ..stored
                },
                similar.clone(),
                0.9
            )
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        cache
            .search(
                &Prompt {
                    temperature: 0.1,
                    ..stored
                },
                similar,
                0.9
            )
            .await
            .unwrap(),
        None
    );

    Qdrant::from_url(&qdrant_url())
        .build()
        .expect("qdrant url is valid")
        .delete_collection(&collection)
        .await
        .expect("test collection is removed");
}

#[tokio::test]
async fn l2_ignores_entries_past_their_ttl() {
    let collection = format!("watergate_test_{}", unique_suffix());
    let writer = SemanticCache::new(&qdrant_url(), &collection, 0).expect("qdrant url is valid");
    writer
        .ensure_collection(3)
        .await
        .expect("qdrant is reachable; run `docker compose up -d qdrant`");

    let messages = probe_messages();
    let prompt = Prompt {
        tenant_id: "tenant-a",
        model: "model-a",
        temperature: 0.0,
        messages: &messages,
    };
    writer
        .insert(&prompt, vec![1.0, 0.0, 0.0], "expired-answer")
        .await
        .expect("qdrant accepts the point");

    assert_eq!(
        writer
            .search(&prompt, vec![1.0, 0.0, 0.0], 0.9)
            .await
            .unwrap(),
        None
    );

    Qdrant::from_url(&qdrant_url())
        .build()
        .expect("qdrant url is valid")
        .delete_collection(&collection)
        .await
        .expect("test collection is removed");
}
