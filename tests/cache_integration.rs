use std::{
    net::TcpListener,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use qdrant_client::Qdrant;
use serde_json::{json, Value};
use watergate::cache::{
    exact::{ExactCache, Prompt},
    read_or_miss,
    semantic::{SemanticCache, DEFAULT_TTL_SECONDS},
};

const QUICK_MISS: Duration = Duration::from_secs(1);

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

fn collection_name(test: &str) -> String {
    format!("watergate_test_{test}_{}", unique_suffix())
}

fn probe_messages() -> Value {
    json!([{ "role": "user", "content": format!("probe-{}", unique_suffix()) }])
}

fn default_options() -> Value {
    json!({ "max_tokens": 100 })
}

fn silent_listener() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port is free");
    let address = listener.local_addr().expect("listener has an address");
    (listener, address.to_string())
}

#[tokio::test]
async fn l1_isolates_tenant_model_temperature_and_options() {
    let cache = ExactCache::connect(&redis_url(), 60).expect("redis url is valid");
    let messages = probe_messages();
    let options = default_options();
    let base = Prompt {
        tenant_id: "tenant-a",
        model: "model-a",
        temperature: 0.0,
        messages: &messages,
        options: &options,
    };
    let other_options = json!({ "max_tokens": 200 });

    cache
        .set(&base, "answer")
        .await
        .expect("redis is reachable; run `docker compose up -d redis`");

    assert_eq!(cache.get(&base).await.unwrap().as_deref(), Some("answer"));
    for other in [
        Prompt {
            tenant_id: "tenant-b",
            ..base
        },
        Prompt {
            model: "model-b",
            ..base
        },
        Prompt {
            temperature: 0.5,
            ..base
        },
        Prompt {
            options: &other_options,
            ..base
        },
    ] {
        assert_eq!(cache.get(&other).await.unwrap(), None);
    }
}

#[tokio::test]
async fn hung_redis_read_is_a_quick_miss() {
    let (_listener, address) = silent_listener();
    let cache = ExactCache::connect(&format!("redis://{address}"), 60).expect("redis url is valid");
    let messages = probe_messages();
    let options = default_options();
    let prompt = Prompt {
        tenant_id: "tenant-a",
        model: "model-a",
        temperature: 0.0,
        messages: &messages,
        options: &options,
    };

    let started = Instant::now();
    let result = cache.get(&prompt).await;
    let elapsed = started.elapsed();

    assert!(elapsed < QUICK_MISS, "read took {elapsed:?}");
    assert_eq!(read_or_miss("l1", result), None);
}

#[tokio::test]
async fn hung_qdrant_search_is_a_quick_miss() {
    let (_listener, address) = silent_listener();
    let started = Instant::now();
    let cache = SemanticCache::new(&format!("http://{address}"), "unused", DEFAULT_TTL_SECONDS)
        .expect("qdrant url is valid");
    let messages = probe_messages();
    let options = default_options();
    let prompt = Prompt {
        tenant_id: "tenant-a",
        model: "model-a",
        temperature: 0.0,
        messages: &messages,
        options: &options,
    };

    let result = cache.search(&prompt, vec![1.0, 0.0, 0.0], 0.9).await;
    let elapsed = started.elapsed();

    assert!(elapsed < QUICK_MISS, "search took {elapsed:?}");
    assert_eq!(read_or_miss("l2", result), None);
}

#[tokio::test]
async fn l2_returns_similar_prompt_only_within_scope() {
    let collection = collection_name("l2_returns_similar_prompt_only_within_scope");
    let cache = SemanticCache::new(&qdrant_url(), &collection, DEFAULT_TTL_SECONDS)
        .expect("qdrant url is valid");
    cache
        .ensure_collection(3)
        .await
        .expect("qdrant is reachable; run `docker compose up -d qdrant`");

    let messages = probe_messages();
    let options = default_options();
    let stored = Prompt {
        tenant_id: "tenant-a",
        model: "model-a",
        temperature: 0.0,
        messages: &messages,
        options: &options,
    };
    cache
        .insert(&stored, vec![1.0, 0.0, 0.0], "semantic-answer")
        .await
        .expect("qdrant accepts the point");

    let similar = vec![0.99, 0.01, 0.0];
    let other_options = json!({ "max_tokens": 200 });
    assert_eq!(
        cache
            .search(&stored, similar.clone(), 0.9)
            .await
            .unwrap()
            .as_deref(),
        Some("semantic-answer")
    );
    for other in [
        Prompt {
            tenant_id: "tenant-b",
            ..stored
        },
        Prompt {
            model: "model-b",
            ..stored
        },
        Prompt {
            temperature: 0.1,
            ..stored
        },
        Prompt {
            options: &other_options,
            ..stored
        },
    ] {
        assert_eq!(
            cache.search(&other, similar.clone(), 0.9).await.unwrap(),
            None
        );
    }

    delete_collection(&collection).await;
}

#[tokio::test]
async fn l2_ignores_entries_past_their_ttl() {
    let collection = collection_name("l2_ignores_entries_past_their_ttl");
    let writer = SemanticCache::new(&qdrant_url(), &collection, 0).expect("qdrant url is valid");
    writer
        .ensure_collection(3)
        .await
        .expect("qdrant is reachable; run `docker compose up -d qdrant`");

    let messages = probe_messages();
    let options = default_options();
    let prompt = Prompt {
        tenant_id: "tenant-a",
        model: "model-a",
        temperature: 0.0,
        messages: &messages,
        options: &options,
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

    delete_collection(&collection).await;
}

#[tokio::test]
async fn concurrent_ensure_collection_calls_both_succeed() {
    let collection = collection_name("concurrent_ensure_collection");
    let first = SemanticCache::new(&qdrant_url(), &collection, DEFAULT_TTL_SECONDS)
        .expect("qdrant url is valid");
    let second = SemanticCache::new(&qdrant_url(), &collection, DEFAULT_TTL_SECONDS)
        .expect("qdrant url is valid");

    let (first_result, second_result) =
        tokio::join!(first.ensure_collection(3), second.ensure_collection(3));

    first_result.expect("first caller succeeds");
    second_result.expect("second caller succeeds");

    delete_collection(&collection).await;
}

async fn delete_collection(collection: &str) {
    Qdrant::from_url(&qdrant_url())
        .build()
        .expect("qdrant url is valid")
        .delete_collection(collection)
        .await
        .expect("test collection is removed");
}

#[tokio::test]
async fn ensure_collection_rejects_a_dimension_mismatch() {
    let collection = collection_name("dimension_mismatch");
    let cache = SemanticCache::new(&qdrant_url(), &collection, DEFAULT_TTL_SECONDS)
        .expect("qdrant url is valid");
    cache
        .ensure_collection(3)
        .await
        .expect("qdrant is reachable; run `docker compose up -d qdrant`");

    let mismatch = cache.ensure_collection(4).await;

    assert!(mismatch.is_err());
    delete_collection(&collection).await;
}
