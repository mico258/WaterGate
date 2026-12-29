# ADR-006: Per-Provider Circuit Breaker & Fallback Chains

<!-- AGENT_STATUS: id=ADR-006 status=IN_PROGRESS done=1 total=3 pct=33% -->
**Progress:** `[███░░░░░░░] 33% (1/3)`

## Status
Accepted

## Context
Upstream providers return `429`, `5xx`, or time out. Retrying a failing provider on every request adds latency and load without improving success rates.

## Decision
Wrap every provider adapter in a state-machine circuit breaker with `Closed`, `Open`, and `Half-Open` states, and route through an ordered fallback chain when a provider is open or fails with `429`, `5xx`, or a timeout. Normalize responses from OpenAI, Anthropic, and Ollama to the OpenAI format.

## Consequences
- A failing provider is skipped quickly instead of consuming each request's timeout budget.
- Failover can route a request to a model with different behavior; the fallback chain must be explicit in config.
- Thresholds (failure count, sliding window, open duration) are not yet chosen.

## Tasks
- [x] Write `docs/adr/006-circuit-breaker-failover.md`.
- [ ] Implement per-provider circuit breaker with sliding failure window.
- [ ] Implement response normalization across OpenAI, Anthropic, and Ollama.
