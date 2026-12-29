use std::{env, process::Command, time::Instant};

use watergate::{
    config::ModelName,
    embedding::{Embedder, FastEmbedAdapter},
};

const THREADS: usize = 2;
const WARMUP_RUNS: usize = 10;
const MEASURED_RUNS: usize = 200;
const SENTENCES: [&str; 5] = [
    "How do I reset my password for the customer portal?",
    "Summarize the quarterly revenue report in three bullet points.",
    "What is the refund policy for annual subscriptions bought in December?",
    "Write a Python function that parses ISO 8601 timestamps.",
    "Translate the following paragraph into Indonesian and keep the tone formal.",
];

fn rss_kb() -> u64 {
    let pid = std::process::id().to_string();
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &pid])
        .output()
        .expect("ps is available");
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap_or(0)
}

fn sentence(index: usize) -> &'static str {
    SENTENCES[index % SENTENCES.len()]
}

fn model_from_args() -> anyhow::Result<ModelName> {
    match env::args().nth(1).as_deref() {
        Some("bge-small-en-v1.5") => Ok(ModelName::BgeSmallEnV15),
        Some("nomic-embed-text-v1.5") => Ok(ModelName::NomicEmbedTextV15),
        _ => anyhow::bail!("usage: embedding_benchmark <bge-small-en-v1.5|nomic-embed-text-v1.5>"),
    }
}

fn main() -> anyhow::Result<()> {
    let model = model_from_args()?;
    {
        let rss_before = rss_kb();
        let started = Instant::now();
        let embedder = FastEmbedAdapter::new(model, THREADS)?;
        let load_time = started.elapsed();
        let rss_after_load = rss_kb();

        for index in 0..WARMUP_RUNS {
            embedder.embed(sentence(index))?;
        }
        let mut latencies = Vec::with_capacity(MEASURED_RUNS);
        for index in 0..MEASURED_RUNS {
            let started = Instant::now();
            embedder.embed(sentence(index))?;
            latencies.push(started.elapsed());
        }
        latencies.sort();
        let percentile =
            |quantile: f64| latencies[((latencies.len() - 1) as f64 * quantile).round() as usize];

        println!(
            "model={model:?} dims={} threads={THREADS} load_ms={} rss_before_kb={rss_before} rss_after_load_kb={rss_after_load} rss_after_embed_kb={} p50_ms={:.2} p95_ms={:.2} p99_ms={:.2}",
            embedder.dimensions(),
            load_time.as_millis(),
            rss_kb(),
            percentile(0.50).as_secs_f64() * 1000.0,
            percentile(0.95).as_secs_f64() * 1000.0,
            percentile(0.99).as_secs_f64() * 1000.0,
        );
    }
    Ok(())
}
