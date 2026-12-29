<p align="center">
  <img src="docs/assets/watergate-icon.svg" width="128" alt="WaterGate icon: a gate with water flowing through it and a Rust crab">
</p>

# WaterGate

An OpenAI-compatible reverse proxy in Rust (`axum` + `tokio`) that sits in front of LLM providers, with dual-layer caching, per-tenant rate limits and budgets, and circuit-breaker failover.

The full product requirements live in [docs/PRD.md](docs/PRD.md). Progress against the milestones is tracked in [PROGRESS.md](PROGRESS.md).

## Status

Initial scaffold only: project layout, config loading, graceful shutdown, `/healthz`, and the local docker-compose stack. The chat completions API, caching, providers and governance are not implemented yet.

## Quickstart

```bash
cp config.example.yaml config.yaml
cargo run
curl http://127.0.0.1:8080/healthz
```

Run the supporting stack (Redis, Qdrant, Postgres, Prometheus, Grafana) and the gateway container:

```bash
export POSTGRES_PASSWORD=<choose-a-local-password>
docker compose up --build
```

## Tests

Integration tests need Postgres, Redis and Qdrant running. `docker compose` reads the whole file, so set `POSTGRES_PASSWORD` first even though only Redis and Qdrant are started:

```bash
export POSTGRES_PASSWORD=<choose-a-local-password>
docker compose up -d postgres redis qdrant
export DATABASE_URL=postgres://gateway:${POSTGRES_PASSWORD}@127.0.0.1:5432/gateway
cargo test
```

## Benchmarks

These are component benchmarks. The chat completions endpoint does not exist yet, so there are no end-to-end numbers for proxy overhead, cached requests or failover.

Measured on 2026-12-29 on an Apple M5 (10 cores, 16 GB, macOS 26.7.1, on battery) with other applications running. Redis and Qdrant ran in local Docker containers. Each latency is the median of three runs. Treat the results as a snapshot of one machine, not as a prediction for a small server.

### Against the PRD targets

| Target | PRD (p95) | Measured (p95) | What was measured |
|--------|-----------|----------------|-------------------|
| L1 cache hit | < 5 ms | 0.10 ms | Key hashing and Redis lookup |
| L2 semantic cache hit | < 35 ms | 19.7 ms | `bge-small-en-v1.5` embedding and Qdrant search |
| Added time to first token | < 2 ms | 0.54 µs | SSE tee with an in-memory upstream |
| Proxy overhead on a miss | < 2 ms | Not measurable yet | Needs the request path |
| Gateway memory, excluding model weights | < 150 MB | Not isolated | The whole process, model included, used 594 MiB idle |

### Cache

1,000 stored entries with 2 KB responses, 1,000 sequential lookups.

| Operation | p50 | p95 | p99 |
|-----------|-----|-----|-----|
| L1 hit | 0.083 ms | 0.098 ms | 0.114 ms |
| L1 miss | 0.082 ms | 0.096 ms | 0.109 ms |
| L2 search only | 6.34 ms | 11.0 ms | 12.3 ms |
| L2 hit (embedding and search) | 13.6 ms | 19.7 ms | 23.3 ms |

### Embedding models

2 CPU threads, 200 sequential single-sentence embeddings, model files already downloaded. Memory is the range over three runs and includes the ONNX runtime.

| Model | Dimensions | Load | p50 | p95 | p99 | Memory after load | Memory after embedding |
|-------|------------|------|-----|-----|-----|-------------------|------------------------|
| `bge-small-en-v1.5` (default) | 384 | 0.95 s | 10.8 ms | 11.3 ms | 11.6 ms | 570–590 MiB | 307–575 MiB |
| `nomic-embed-text-v1.5` | 768 | 1.40 s | 20.3 ms | 21.2 ms | 23.2 ms | 1,174–1,364 MiB | 709–712 MiB |

### SSE tee

1,000 in-memory streams of 2,000 events. The raw stream's time to first chunk is at the limit of the clock's resolution.

| Measurement | Raw stream | Through the tee |
|-------------|------------|-----------------|
| Time to first chunk, p50 | ≤ 41 ns | 417 ns |
| Time to first chunk, p95 | 42 ns | 541 ns |
| Time per chunk, p50 | 1.6 ns | 363 ns |

### HTTP server baseline

`/healthz` served about 205,000 requests per second with no failures (`ab`, 50,000 requests, 50 keep-alive connections, over loopback). It does no work per request, so this is an upper bound for the HTTP layer and not gateway throughput.

### Reproduce

Start Redis and Qdrant as described in [Tests](#tests), then run the benchmarks one at a time. LTO is turned off because the ONNX Runtime does not link with it on macOS (see [ADR-003](docs/adr/003-local-embeddings.md)).

```bash
cargo build --release --config profile.release.lto=false --examples
target/release/examples/cache_benchmark
target/release/examples/embedding_benchmark bge-small-en-v1.5
target/release/examples/embedding_benchmark nomic-embed-text-v1.5
target/release/examples/sse_tee_benchmark
```

For the HTTP baseline, build and start the gateway, then run:

```bash
ab -k -n 50000 -c 50 http://127.0.0.1:8080/healthz
```

## Configuration

The gateway reads its config file from the path in `GATEWAY_CONFIG` (default `config.yaml`). Start from [config.example.yaml](config.example.yaml). The Postgres connection string is read from the environment variable named in `database.url_env` (default `DATABASE_URL`). Secrets such as provider API keys must come from environment variables or a secrets manager, never from the config file.
