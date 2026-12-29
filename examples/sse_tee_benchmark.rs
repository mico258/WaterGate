use std::time::{Duration, Instant};

use bytes::Bytes;
use futures_util::{stream, Stream, StreamExt};
use watergate::providers::stream_tee::SseTee;

const RUNS: usize = 1_000;
const CHUNKS_PER_STREAM: usize = 2_000;
const EVENT: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"token \"}}]}\n\n";

fn upstream() -> impl Stream<Item = Result<Bytes, std::convert::Infallible>> + Unpin {
    stream::iter((0..CHUNKS_PER_STREAM).map(|_| Ok(Bytes::from_static(EVENT.as_bytes()))))
}

fn percentile(sorted: &[Duration], quantile: f64) -> Duration {
    sorted[((sorted.len() - 1) as f64 * quantile).round() as usize]
}

async fn time_to_first_chunk_raw() -> Duration {
    let mut stream = upstream();
    let started = Instant::now();
    stream.next().await;
    started.elapsed()
}

async fn time_to_first_chunk_tee() -> Duration {
    let mut stream = SseTee::new(upstream(), |_completed| {});
    let started = Instant::now();
    stream.next().await;
    started.elapsed()
}

async fn drain_raw() -> Duration {
    let started = Instant::now();
    let mut stream = upstream();
    while stream.next().await.is_some() {}
    started.elapsed()
}

async fn drain_tee() -> Duration {
    let started = Instant::now();
    let mut stream = SseTee::new(upstream(), |_completed| {});
    while stream.next().await.is_some() {}
    started.elapsed()
}

fn report(label: &str, mut samples: Vec<Duration>) {
    samples.sort();
    println!(
        "{label}: p50={:?} p95={:?} p99={:?}",
        percentile(&samples, 0.50),
        percentile(&samples, 0.95),
        percentile(&samples, 0.99)
    );
}

fn main() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime starts");
    runtime.block_on(async {
        let mut raw_first = Vec::with_capacity(RUNS);
        let mut tee_first = Vec::with_capacity(RUNS);
        for _ in 0..RUNS {
            raw_first.push(time_to_first_chunk_raw().await);
            tee_first.push(time_to_first_chunk_tee().await);
        }
        report("time_to_first_chunk raw", raw_first);
        report("time_to_first_chunk tee", tee_first);

        let mut raw_total = Vec::with_capacity(RUNS);
        let mut tee_total = Vec::with_capacity(RUNS);
        for _ in 0..RUNS {
            raw_total.push(drain_raw().await);
            tee_total.push(drain_tee().await);
        }
        raw_total.sort();
        tee_total.sort();
        let per_chunk = |total: Duration| total.as_nanos() as f64 / CHUNKS_PER_STREAM as f64;
        println!(
            "per_chunk_ns raw_p50={:.1} tee_p50={:.1}",
            per_chunk(percentile(&raw_total, 0.50)),
            per_chunk(percentile(&tee_total, 0.50))
        );
    });
}
