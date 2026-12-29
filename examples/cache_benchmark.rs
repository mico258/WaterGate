use std::{
    env,
    time::{Duration, Instant},
};

use anyhow::ensure;
use qdrant_client::Qdrant;
use serde_json::{json, Value};
use watergate::{
    cache::{
        exact::{ExactCache, Prompt},
        semantic::SemanticCache,
    },
    config::ModelName,
    embedding::{Embedder, FastEmbedAdapter},
};

const THREADS: usize = 2;
const STORED_ENTRIES: usize = 1_000;
const WARMUP_RUNS: usize = 50;
const MEASURED_RUNS: usize = 1_000;
const TTL_SECONDS: u64 = 600;
const MIN_SCORE: f32 = 0.95;
const RESPONSE_BYTES: usize = 2_048;

fn env_or(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.into())
}

fn question(index: usize) -> String {
    format!("How do I change the delivery address for order number {index}?")
}

fn messages(index: usize) -> Value {
    json!([{ "role": "user", "content": question(index) }])
}

fn prompt<'a>(tenant_id: &'a str, messages: &'a Value, options: &'a Value) -> Prompt<'a> {
    Prompt {
        tenant_id,
        model: "benchmark-model",
        temperature: 0.0,
        messages,
        options,
    }
}

fn report(label: &str, samples: &[Duration]) {
    let mut sorted = samples[WARMUP_RUNS..].to_vec();
    sorted.sort();
    let percentile = |quantile: f64| {
        sorted[((sorted.len() - 1) as f64 * quantile).round() as usize].as_secs_f64() * 1000.0
    };
    println!(
        "{label}: p50_ms={:.3} p95_ms={:.3} p99_ms={:.3}",
        percentile(0.50),
        percentile(0.95),
        percentile(0.99)
    );
}

async fn benchmark_l1(tenant: &str, options: &Value, response: &str) -> anyhow::Result<()> {
    let cache = ExactCache::connect(&env_or("REDIS_URL", "redis://127.0.0.1:6379"), TTL_SECONDS)?;
    for index in 0..STORED_ENTRIES {
        let messages = messages(index);
        cache
            .set(&prompt(tenant, &messages, options), response)
            .await?;
    }

    let mut hits = Vec::new();
    let mut misses = Vec::new();
    for run in 0..WARMUP_RUNS + MEASURED_RUNS {
        let stored = messages(run % STORED_ENTRIES);
        let started = Instant::now();
        let hit = cache.get(&prompt(tenant, &stored, options)).await?;
        hits.push(started.elapsed());
        ensure!(hit.is_some(), "expected an L1 hit");

        let absent = messages(STORED_ENTRIES + run);
        let started = Instant::now();
        let miss = cache.get(&prompt(tenant, &absent, options)).await?;
        misses.push(started.elapsed());
        ensure!(miss.is_none(), "expected an L1 miss");
    }
    report("l1_hit", &hits);
    report("l1_miss", &misses);
    Ok(())
}

async fn benchmark_l2(
    cache: &SemanticCache,
    embedder: &FastEmbedAdapter,
    tenant: &str,
    options: &Value,
    response: &str,
) -> anyhow::Result<()> {
    cache
        .ensure_collection(embedder.dimensions() as u64)
        .await?;
    for index in 0..STORED_ENTRIES {
        let messages = messages(index);
        let vector = embedder.embed(&question(index))?;
        cache
            .insert(&prompt(tenant, &messages, options), vector, response)
            .await?;
    }

    let mut searches = Vec::new();
    let mut lookups = Vec::new();
    for run in 0..WARMUP_RUNS + MEASURED_RUNS {
        let index = run % STORED_ENTRIES;
        let messages = messages(index);
        let text = question(index);
        let started = Instant::now();
        let vector = embedder.embed(&text)?;
        let embedded = started.elapsed();
        let hit = cache
            .search(&prompt(tenant, &messages, options), vector, MIN_SCORE)
            .await?;
        let total = started.elapsed();
        ensure!(hit.is_some(), "expected an L2 hit");
        searches.push(total - embedded);
        lookups.push(total);
    }
    report("l2_search_only", &searches);
    report("l2_hit_embed_and_search", &lookups);
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let run_id = format!("watergate_benchmark_{}", std::process::id());
    let options = json!({ "max_tokens": 100 });
    let response = "x".repeat(RESPONSE_BYTES);
    benchmark_l1(&run_id, &options, &response).await?;

    let qdrant_url = env_or("QDRANT_URL", "http://127.0.0.1:6334");
    let embedder = FastEmbedAdapter::new(ModelName::BgeSmallEnV15, THREADS)?;
    let cache = SemanticCache::new(&qdrant_url, &run_id, TTL_SECONDS)?;
    let result = benchmark_l2(&cache, &embedder, &run_id, &options, &response).await;
    Qdrant::from_url(&qdrant_url)
        .build()?
        .delete_collection(&run_id)
        .await?;
    result
}
