# ADR-001: Rust (`axum` + `tokio`) for the Proxy Runtime

<!-- AGENT_STATUS: id=ADR-001 status=DONE done=3 total=3 pct=100% -->
**Progress:** `[██████████] 100% (3/3)`

## Status
Accepted

## Context
The gateway must run on constrained hardware (2 vCPU / 2 GB container limits) with sub-millisecond forwarding overhead and a small, predictable memory footprint.

## Decision
Use Rust with `axum`, `tokio`, `tower-http`, and `reqwest` instead of Go or Python.

## Consequences
- Zero GC and a predictable memory footprint: the PRD estimates ~30–65 MB under load, versus more than 350 MB for an equivalent Python service.
- Higher compile times and a steeper learning curve than Go.

## Implementation Decisions
| # | Decision | Choice | Status |
|---|----------|--------|--------|
| 1 | Graceful shutdown trigger | `ctrl_c` only (no SIGTERM handling yet) | Chosen; add SIGTERM before the Docker stack is used in CI |
| 2 | Request tracing | `tower-http` `TraceLayer` with default levels (per-request logs at DEBUG) | Chosen |
| 3 | Log format | Human-readable `tracing-subscriber` text via `RUST_LOG`, default `info` | Chosen; JSON output deferred to Milestone 5 |
| 4 | Load tool | ApacheBench (`ab`), because it was the only one installed | **Open:** PRD specifies k6 for Milestone 5 |
| 5 | Load profile | 200,000 requests, concurrency 50, keep-alive, `GET /healthz` | Chosen; confirm before the Milestone 5 numbers |
| 6 | Benchmark hardware | Native release build on the developer Mac | **Open:** PRD targets a 2 vCPU / 2 GB container; re-run there |
| 7 | Benchmark snapshots in repo | Results recorded here only; raw output not committed | **Open:** PRD wants committed snapshots in `benchmarks/results/` |
| 8 | Toolchain pin | Stable Rust, no `rust-toolchain` file | Chosen |

## Benchmark Baseline
Release build (`cargo build --release`, LTO, stripped), `GATEWAY_CONFIG=config.example.yaml`, run on the developer Mac.

| Measurement | Value |
|-------------|-------|
| Idle RSS (3 s after start) | 2.7 MB |
| Peak RSS under load | 4.9 MB |
| RSS after load | 4.9 MB |
| Throughput (`ab -n 200000 -c 50 -k`) | ~200,500 req/s |
| Mean latency per request | 0.249 ms (0.005 ms across concurrent requests) |
| Failed requests | 0 |

Caveats: `ab` ran on the same machine as the gateway, and RSS was sampled every 0.2 s, so a very short spike could be missed. Both numbers are for `/healthz`, which does no upstream or cache work, so they measure the proxy's floor, not a realistic workload.

## Tasks
- [x] Write `docs/adr/001-rust-runtime.md` with memory/latency trade-offs.
- [x] Scaffold `axum` server with graceful shutdown and `tower-http` tracing.
- [x] Benchmark baseline idle and under-load RSS memory usage. *(Local baseline above; constrained-hardware run is decision 6.)*
