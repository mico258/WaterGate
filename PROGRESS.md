# WaterGate Progress

Mirror of the milestone status in [docs/PRD.md](docs/PRD.md). ADR implementation is intentionally out of scope for now.

<!-- AGENT_STATUS: id=M1 status=IN_PROGRESS done=1 total=4 pct=25% -->
### Milestone 1: Core Proxy & Provider Abstraction
**Progress:** `[██░░░░░░░░] 25% (1/4)`
- [x] Scaffold Rust project, `config.yaml` loader, and `docker-compose.yml` (Redis, Qdrant, Postgres, Prometheus, Grafana).
- [ ] Implement OpenAI-compatible `POST /v1/chat/completions` handler (non-streaming).
- [ ] Build `LlmProvider` trait with OpenAI and Ollama/mock adapters.
- [ ] Add `/healthz` and `/metrics` (Prometheus) endpoints.

<!-- AGENT_STATUS: id=M2 status=NOT_STARTED done=0 total=4 pct=0% -->
### Milestone 2: Dual-Layer Semantic Cache & Local Embeddings
**Progress:** `[░░░░░░░░░░] 0% (0/4)`
- [ ] Implement L1 Redis exact-match cache with `X-Cache-Status: HIT-L1 | HIT-L2 | MISS` response headers.
- [ ] Integrate `fastembed-rs` behind the `Embedder` trait with config-driven model selection.
- [ ] Implement L2 Qdrant semantic search with `tenant_id`, `model`, and `temperature` filters.
- [ ] Add integration tests verifying cache isolation across tenants and models.

<!-- AGENT_STATUS: id=M3 status=NOT_STARTED done=0 total=4 pct=0% -->
### Milestone 3: SSE Streaming, Circuit Breakers & Failover
**Progress:** `[░░░░░░░░░░] 0% (0/4)`
- [ ] Implement SSE pass-through streaming with async cache teeing.
- [ ] Add Anthropic provider adapter with OpenAI-format response normalization.
- [ ] Implement per-provider circuit breaker and configurable fallback chain.
- [ ] Add chaos tests simulating `429` and `503` upstream outages.

<!-- AGENT_STATUS: id=M4 status=NOT_STARTED done=0 total=4 pct=0% -->
### Milestone 4: Tenant Governance & Async Control Plane
**Progress:** `[░░░░░░░░░░] 0% (0/4)`
- [ ] Create Postgres migrations (`tenants`, `api_keys`, `usage_logs`) with `sqlx`.
- [ ] Implement virtual API key authentication middleware.
- [ ] Implement Redis Lua token-bucket rate limiter and USD budget cap enforcement.
- [ ] Implement async `mpsc` batch logger to Postgres.

<!-- AGENT_STATUS: id=M5 status=NOT_STARTED done=0 total=4 pct=0% -->
### Milestone 5: Benchmarking, Observability & Portfolio Polish
**Progress:** `[░░░░░░░░░░] 0% (0/4)`
- [ ] Build pre-provisioned Grafana dashboard (RPS, p99 overhead, cache hit %, cost saved, RSS memory).
- [ ] Write `k6` load-test scripts (cold cache, warm semantic cache, failover storm).
- [ ] Run benchmarks on constrained hardware (e.g., 2 vCPU / 2GB RAM container limits) and record results.
- [ ] Finalize `README.md` with architecture diagram, benchmark tables, and "What Broke & How I Fixed It" section.
