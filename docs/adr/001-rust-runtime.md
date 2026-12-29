# ADR-001: Rust (`axum` + `tokio`) for the Proxy Runtime

<!-- AGENT_STATUS: id=ADR-001 status=IN_PROGRESS done=1 total=3 pct=33% -->
**Progress:** `[███░░░░░░░] 33% (1/3)`

## Status
Accepted

## Context
The gateway must run on constrained hardware (2 vCPU / 2 GB container limits) with sub-millisecond forwarding overhead and a small, predictable memory footprint.

## Decision
Use Rust with `axum`, `tokio`, `tower-http`, and `reqwest` instead of Go or Python.

## Consequences
- Zero GC and a predictable memory footprint: the PRD estimates ~30–65 MB under load, versus more than 350 MB for an equivalent Python service.
- Higher compile times and a steeper learning curve than Go.
- Benchmarks in ADR-001 task 3 must confirm these estimates before they are used in the README.

## Tasks
- [x] Write `docs/adr/001-rust-runtime.md` with memory/latency trade-offs.
- [ ] Scaffold `axum` server with graceful shutdown and `tower-http` tracing. *(Graceful shutdown is in place; `tower-http` tracing is not yet added.)*
- [ ] Benchmark baseline idle and under-load RSS memory usage.
