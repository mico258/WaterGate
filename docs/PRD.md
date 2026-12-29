# PRD: Semantic-Cache & Multi-Model LLM Gateway (Rust)

## 1. Executive Summary
A high-throughput, low-memory, OpenAI-compatible reverse proxy written in **Rust** (`axum` + `tokio`) designed to run efficiently on constrained hardware. It sits between client applications and upstream LLM providers (OpenAI, Anthropic, local Ollama/vLLM) to reduce API spend via dual-layer (exact + semantic) caching, enforce per-tenant rate limits and budgets, and guarantee uptime through circuit breakers and automatic provider failover.

## 2. Goals & Non-Goals

| Goals (In Scope) | Non-Goals (Out of Scope) |
| :--- | :--- |
| Sub-millisecond proxy overhead and <100MB baseline RAM footprint | Building a chat UI or frontend dashboard (use Grafana for observability) |
| OpenAI `/v1/chat/completions` compatibility (including SSE `stream: true`) | Document ingestion / RAG chunking pipelines |
| Swappable local ONNX embedding model for semantic caching (`fastembed-rs` / `ort`) | Fine-tuning or hosting LLMs inside the gateway binary |
| Per-tenant virtual API keys, token-bucket rate limits, and hard spend caps | Multi-region active-active replication |
| Reproducible `k6` load-test benchmarks and automated failover verification | Complex prompt-engineering or guardrail moderation |

---

## 3. System Architecture & Tech Stack

| Layer | Technology | Rationale |
| :--- | :--- | :--- |
| **Proxy Runtime** | **Rust** (`axum`, `tokio`, `tower-http`, `reqwest`) | Zero-GC, predictable memory footprint (~30–65MB under load vs. >350MB in Python) and sub-millisecond forwarding overhead. |
| **L1 Cache & Rate Limiter** | **Redis / Valkey** (`deadpool-redis`) | Atomic Lua-script token-bucket rate limiting and ~1ms exact-match response caching. |
| **L2 Semantic Cache** | **Qdrant** (`qdrant-client`) | Sub-10ms HNSW vector search with strict payload filtering (`tenant_id`, `model`, `temperature`, `options_hash`). |
| **Local Embedding Engine** | **`fastembed-rs` (ONNX Runtime)** | In-process or sidecar CPU inference with zero PyTorch dependency; supports hot-swapping models (e.g., `bge-small-en-v1.5`, `nomic-embed-text-v1.5`) via config. |
| **Control Plane DB** | **PostgreSQL** (`sqlx`) | Compile-time checked SQL for virtual API keys, tenant budgets, routing policies, and async usage audit logs. |
| **Observability** | **Prometheus + Grafana + `tracing` (OTel)** | Structured logs and real-time p50/p95/p99 latency, cache hit rate, TTFT, and token burn metrics. |
| **Load Testing** | **k6** | Scriptable concurrency tests to validate RPS, memory ceiling, and failover behavior. |

---

## 4. Functional & Non-Functional Requirements

### Functional Requirements
1. **Unified API:** Accept standard OpenAI `POST /v1/chat/completions` payloads and translate/normalize requests and responses across OpenAI, Anthropic, and local Ollama/vLLM backends.
2. **Dual-Layer Caching:**
   * **L1 (Exact):** SHA-256 hash of `(tenant_id, model, temperature, messages, options)` checked in Redis, where `options` holds every other output-affecting request parameter (`tools`, `response_format`, `max_tokens`, `top_p`, `seed`, `n`, and similar).
   * **L2 (Semantic):** On L1 miss (and `temperature <= 0.2`), embed the prompt locally and query Qdrant for cosine similarity `>= threshold` (configurable per tenant, default `0.92`), filtered by `tenant_id`, `model`, `temperature` and `options_hash`.
3. **Tunable Local Embeddings:** Abstract embedding behind a Rust `Embedder` trait so the model name, vector dimensions (e.g., Matryoshka truncation), and similarity threshold can be changed via `config.yaml` without code changes.
4. **Streaming (SSE) Teeing:** Proxy upstream SSE chunks to the client immediately while buffering chunks in memory; asynchronously write the assembled response to L1/L2 cache and Postgres on `[DONE]`.
5. **Resilience:** Per-provider circuit breaker (`Closed -> Open -> Half-Open`) with configurable fallback chains on `429`, `5xx`, or upstream timeout.
6. **Tenant Governance:** Virtual API key auth, Redis-backed token-bucket rate limiting, and monthly/daily USD budget enforcement.

### Non-Functional Requirements (Target SLOs)
* **Proxy Overhead (Cache Miss):** `< 2ms` p95 (excluding local embedding & upstream LLM latency).
* **L1 Cache Hit Latency:** `< 5ms` p95.
* **L2 Semantic Cache Hit Latency:** `< 35ms` p95 on CPU.
* **Memory Ceiling:** `< 150MB` RSS for the Rust gateway binary (excluding ONNX model weights in RAM).

---

## 5. Agent-Readable Progress Specification

To let AI coding agents (Cursor, Claude Code, Windsurf, etc.) reliably read and update project state, every **ADR** and **Milestone** uses a standardized status block:
* **Machine-parseable header:** `<!-- AGENT_STATUS: id=<ID> status=<NOT_STARTED|IN_PROGRESS|DONE> done=<X> total=<Y> pct=<Z>% -->`
* **Visual progress bar:** `[░░░░░░░░░░] 0% (0/Y)` (use `█` for completed 10% increments, `░` for remaining).
* **Standard Markdown checkboxes:** `- [ ]` / `- [x]` so agents can count completed items deterministically.

---

## 6. Architecture Decision Records (ADRs)

### ADR-001: Rust (`axum` + `tokio`) for the Proxy Runtime
<!-- AGENT_STATUS: id=ADR-001 status=NOT_STARTED done=0 total=3 pct=0% -->
**Progress:** `[░░░░░░░░░░] 0% (0/3)`
* **Decision:** Use Rust with `axum`, `tokio`, and `reqwest` instead of Go or Python to maximize memory efficiency on constrained hardware.
* **Tasks:**
  - [ ] Write `docs/adr/001-rust-runtime.md` with memory/latency trade-offs.
  - [ ] Scaffold `axum` server with graceful shutdown and `tower-http` tracing.
  - [ ] Benchmark baseline idle and under-load RSS memory usage.

### ADR-002: Dual-Layer Caching (L1 Exact Redis -> L2 Semantic Qdrant)
<!-- AGENT_STATUS: id=ADR-002 status=NOT_STARTED done=0 total=3 pct=0% -->
**Progress:** `[░░░░░░░░░░] 0% (0/3)`
* **Decision:** Check L1 SHA-256 exact match in Redis before invoking local embeddings + Qdrant L2 search; enforce strict `tenant_id` + `model` + `temperature` scoping.
* **Tasks:**
  - [ ] Write `docs/adr/002-dual-layer-cache.md` defining cache key schema and TTLs.
  - [ ] Implement L1 Redis exact cache with deterministic JSON canonicalization.
  - [ ] Implement L2 Qdrant vector lookup with metadata payload filters.

### ADR-003: Tunable Local Embedding Model (`fastembed-rs` / ONNX)
<!-- AGENT_STATUS: id=ADR-003 status=NOT_STARTED done=0 total=4 pct=0% -->
**Progress:** `[░░░░░░░░░░] 0% (0/4)`
* **Decision:** Run a local ONNX embedding model behind a Rust `Embedder` trait so models (e.g., `bge-small-en-v1.5`, `nomic-embed-text-v1.5`), thread counts, and similarity thresholds can be tuned or swapped via config without code changes.
* **Tasks:**
  - [ ] Write `docs/adr/003-local-embeddings.md` comparing local ONNX vs. external API embeddings.
  - [ ] Define `Embedder` trait and implement `FastEmbedAdapter` with configurable model + CPU threads.
  - [ ] Add collection dimension auto-check on startup (prevent Qdrant dimension mismatch on model swap).
  - [ ] Benchmark CPU embedding latency and RAM usage across 2 candidate models.

### ADR-004: Async Telemetry & Keeping Postgres Off the Critical Path
<!-- AGENT_STATUS: id=ADR-004 status=NOT_STARTED done=0 total=3 pct=0% -->
**Progress:** `[░░░░░░░░░░] 0% (0/3)`
* **Decision:** Push usage logs and token accounting to a bounded `tokio::sync::mpsc` channel flushed in batches to Postgres; enforce live budgets via Redis counters.
* **Tasks:**
  - [ ] Write `docs/adr/004-async-telemetry.md` detailing backpressure and drop policies.
  - [ ] Implement async batch writer to PostgreSQL via `sqlx`.
  - [ ] Implement Redis-backed real-time budget check with periodic Postgres sync.

### ADR-005: SSE Streaming Pass-Through & Async Cache Teeing
<!-- AGENT_STATUS: id=ADR-005 status=NOT_STARTED done=0 total=3 pct=0% -->
**Progress:** `[░░░░░░░░░░] 0% (0/3)`
* **Decision:** Stream upstream SSE chunks directly to clients with zero buffering delay while teeing chunks into an accumulator that populates L1/L2 cache asynchronously after `[DONE]`.
* **Tasks:**
  - [ ] Write `docs/adr/005-sse-streaming-tee.md`.
  - [ ] Implement `Stream` wrapper that yields chunks immediately and collects full text + token usage.
  - [ ] Verify TTFT overhead is `< 2ms` on streamed responses.

### ADR-006: Per-Provider Circuit Breaker & Fallback Chains
<!-- AGENT_STATUS: id=ADR-006 status=NOT_STARTED done=0 total=3 pct=0% -->
**Progress:** `[░░░░░░░░░░] 0% (0/3)`
* **Decision:** Wrap every upstream provider adapter in a state-machine circuit breaker (`Closed`, `Open`, `Half-Open`) with ordered fallback routing.
* **Tasks:**
  - [ ] Write `docs/adr/006-circuit-breaker-failover.md`.
  - [ ] Implement per-provider circuit breaker with sliding failure window.
  - [ ] Implement response normalization across OpenAI, Anthropic, and Ollama.

---

## 7. Phased Milestone Plan

### Milestone 1: Core Proxy & Provider Abstraction
<!-- AGENT_STATUS: id=M1 status=NOT_STARTED done=0 total=4 pct=0% -->
**Progress:** `[░░░░░░░░░░] 0% (0/4)`
* - [ ] Scaffold Rust project, `config.yaml` loader, and `docker-compose.yml` (Redis, Qdrant, Postgres, Prometheus, Grafana).
* - [ ] Implement OpenAI-compatible `POST /v1/chat/completions` handler (non-streaming).
* - [ ] Build `LlmProvider` trait with OpenAI and Ollama/mock adapters.
* - [ ] Add `/healthz` and `/metrics` (Prometheus) endpoints.

### Milestone 2: Dual-Layer Semantic Cache & Local Embeddings
<!-- AGENT_STATUS: id=M2 status=NOT_STARTED done=0 total=4 pct=0% -->
**Progress:** `[░░░░░░░░░░] 0% (0/4)`
* - [ ] Implement L1 Redis exact-match cache with `X-Cache-Status: HIT-L1 | HIT-L2 | MISS` response headers.
* - [ ] Integrate `fastembed-rs` behind the `Embedder` trait with config-driven model selection.
* - [ ] Implement L2 Qdrant semantic search with `tenant_id`, `model`, `temperature`, and `options_hash` filters.
* - [ ] Add integration tests verifying cache isolation across tenants and models.

### Milestone 3: SSE Streaming, Circuit Breakers & Failover
<!-- AGENT_STATUS: id=M3 status=NOT_STARTED done=0 total=4 pct=0% -->
**Progress:** `[░░░░░░░░░░] 0% (0/4)`
* - [ ] Implement SSE pass-through streaming with async cache teeing.
* - [ ] Add Anthropic provider adapter with OpenAI-format response normalization.
* - [ ] Implement per-provider circuit breaker and configurable fallback chain.
* - [ ] Add chaos tests simulating `429` and `503` upstream outages.

### Milestone 4: Tenant Governance & Async Control Plane
<!-- AGENT_STATUS: id=M4 status=NOT_STARTED done=0 total=4 pct=0% -->
**Progress:** `[░░░░░░░░░░] 0% (0/4)`
* - [ ] Create Postgres migrations (`tenants`, `api_keys`, `usage_logs`) with `sqlx`.
* - [ ] Implement virtual API key authentication middleware.
* - [ ] Implement Redis Lua token-bucket rate limiter and USD budget cap enforcement.
* - [ ] Implement async `mpsc` batch logger to Postgres.

### Milestone 5: Benchmarking, Observability & Portfolio Polish
<!-- AGENT_STATUS: id=M5 status=NOT_STARTED done=0 total=4 pct=0% -->
**Progress:** `[░░░░░░░░░░] 0% (0/4)`
* - [ ] Build pre-provisioned Grafana dashboard (RPS, p99 overhead, cache hit %, cost saved, RSS memory).
* - [ ] Write `k6` load-test scripts (cold cache, warm semantic cache, failover storm).
* - [ ] Run benchmarks on constrained hardware (e.g., 2 vCPU / 2GB RAM container limits) and record results.
* - [ ] Finalize `README.md` with architecture diagram, benchmark tables, and "What Broke & How I Fixed It" section.

---

## 8. Repository Folder Structure

```text
watergate/
├── Cargo.toml                  # Workspace/crate manifest & release optimization profiles (LTO, strip)
├── Cargo.lock
├── README.md                   # Portfolio showcase: benchmarks, architecture, quickstart
├── PROGRESS.md                 # Single-file agent-readable mirror of ADR & Milestone progress bars
├── config.example.yaml         # Tunable models, thresholds, fallback chains, rate limits
├── docker-compose.yml          # One-command stack: gateway, redis, qdrant, postgres, prometheus, grafana
├── Dockerfile                  # Multi-stage distroless/alpine Rust build
├── docs/
│   ├── PRD.md                  # This Product Requirements Document
│   └── adr/
│       ├── 001-rust-runtime.md
│       ├── 002-dual-layer-cache.md
│       ├── 003-local-embeddings.md
│       ├── 004-async-telemetry.md
│       ├── 005-sse-streaming-tee.md
│       └── 006-circuit-breaker-failover.md
├── migrations/                 # sqlx Postgres migrations
│   └── 0001_init_control_plane.sql
├── deploy/
│   ├── prometheus/
│   │   └── prometheus.yml
│   └── grafana/
│       ├── provisioning/
│       └── dashboards/
│           └── gateway-overview.json
├── benchmarks/
│   ├── k6/
│   │   ├── cache_hit_load.js
│   │   ├── semantic_miss_load.js
│   │   └── failover_chaos.js
│   └── results/                # Committed benchmark snapshots for README proof
├── src/
│   ├── main.rs                 # Bootstrap, config loading, graceful shutdown
│   ├── config.rs               # Strongly-typed YAML + env config structs
│   ├── error.rs                # Unified AppError -> OpenAI-compatible JSON error responses
│   ├── api/
│   │   ├── mod.rs
│   │   ├── router.rs           # Axum router & Tower middleware stack
│   │   ├── chat.rs             # POST /v1/chat/completions (sync + SSE streaming)
│   │   └── health.rs           # /healthz, /readyz, /metrics
│   ├── middleware/
│   │   ├── mod.rs
│   │   ├── auth.rs             # Virtual API key validation
│   │   └── rate_limit.rs       # Redis Lua token-bucket & budget guard
│   ├── cache/
│   │   ├── mod.rs              # Dual-layer cache orchestrator (L1 -> L2)
│   │   ├── exact.rs            # L1 Redis SHA-256 cache
│   │   ├── semantic.rs         # L2 Qdrant vector cache with payload filtering
│   │   └── embedder.rs         # Embedder trait + swappable fastembed-rs (ONNX) impl
│   ├── providers/
│   │   ├── mod.rs              # LlmProvider trait + OpenAI-compatible types
│   │   ├── openai.rs
│   │   ├── anthropic.rs        # Request/response translator
│   │   ├── ollama.rs           # Local fallback provider
│   │   └── stream_tee.rs       # SSE pass-through + async buffer accumulator
│   ├── resilience/
│   │   ├── mod.rs
│   │   ├── circuit_breaker.rs  # Closed/Open/Half-Open state machine
│   │   └── router.rs           # Fallback chain executor
│   └── telemetry/
│       ├── mod.rs
│       ├── metrics.rs          # Prometheus counters/histograms
│       └── usage_writer.rs     # Async mpsc channel -> Postgres batch inserter
└── tests/
    ├── integration_cache.rs
    ├── integration_failover.rs
    └── mock_upstream.rs        # Wiremock/Axum mock LLM server for deterministic CI tests
```