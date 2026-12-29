# ADR-006: Per-Provider Circuit Breaker & Fallback Chains

<!-- AGENT_STATUS: id=ADR-006 status=DONE done=3 total=3 pct=100% -->
**Progress:** `[██████████] 100% (3/3)`

## Status
Accepted

## Context
Upstream providers return `429`, `5xx`, or time out. Retrying a failing provider on every request adds latency and load without improving success rates.

## Decision
Wrap every provider adapter in a state-machine circuit breaker with `Closed`, `Open`, and `Half-Open` states, and route through an ordered fallback chain when a provider is open or fails with `429`, `5xx`, or a timeout. Normalize responses from OpenAI, Anthropic, and Ollama to the OpenAI format.

## Consequences
- A failing provider is skipped quickly instead of consuming each request's timeout budget.
- Failover can route a request to a model with different behavior; the fallback chain must be explicit in config.
- Thresholds (failure count, sliding window, open duration) are chosen below.

## Implementation Decisions
| # | Decision | Choice | Status |
|---|----------|--------|--------|
| 1 | State machine | `Closed`, `Open { since }`, `HalfOpen` in `src/providers/circuit_breaker.rs` | Chosen |
| 2 | Failure threshold | 5 failures inside a sliding 30 s window opens the breaker | Chosen; passed to `CircuitBreaker::new`, not yet read from config |
| 3 | Open duration | 30 s, then the breaker moves to `HalfOpen` on the next `allow` | Chosen |
| 4 | Probe policy | `HalfOpen` admits exactly one call. A success closes the breaker and clears the window. A failure reopens it for another full open duration. | Chosen |
| 5 | Counted failures | HTTP `429` and `5xx`, plus timeouts reported by the caller. Other `4xx` responses are not failures. | Chosen; `counts_as_failure` covers status codes, timeouts are the caller's |
| 6 | Time source | `allow`, `on_failure` take an `Instant`, so tests use fixed times and do not sleep | Chosen |
| 7 | Normalization target | OpenAI `chat.completion` shape: `id`, `created`, `model`, `choices[0].message`, `finish_reason`, `usage` | Chosen |
| 8 | Anthropic mapping | `text` blocks are joined; `max_tokens` becomes `length`, `tool_use` becomes `tool_calls`, anything else becomes `stop`; `input_tokens` and `output_tokens` become prompt and completion tokens | Chosen |
| 9 | Ollama mapping | `message.content` is used; `done_reason` `length` becomes `length`, anything else becomes `stop`; `prompt_eval_count` and `eval_count` become tokens | Chosen |
| 10 | Malformed upstream body | Returns an error instead of guessing | Chosen |
| 11 | Response id and timestamp | Supplied by the caller. Anthropic and Ollama do not give an OpenAI-style id and `created` in the same form. | Chosen |

## Open Questions
- The fallback chain executor (`router.rs` in the PRD layout) and the per-provider adapters that call upstream over HTTP are not built. The breaker and normalizers are tested in isolation. Nothing routes a request through them yet, because the chat handler and `LlmProvider` trait (Milestone 1) do not exist.
- Request translation to Anthropic and Ollama formats is not built. Only response normalization is covered by this ADR's tasks.
- The fallback chain must be explicit in `config.yaml`. The config schema for it is not written.
- Breaker state is per process. Multiple gateway replicas each track their own failures. A shared state in Redis is not planned unless it becomes a problem.

## Verification
- Unit tests (`src/providers/circuit_breaker.rs`): stays closed below threshold, opens at threshold, failures outside the window are ignored, one probe after the open duration, a successful probe closes, a failed probe reopens, `429` and `5xx` count and `4xx` does not.
- Unit tests (`src/providers/normalize.rs`): Anthropic text joining, finish reason mapping, tool-use with no text, rejection of non-message bodies; Ollama usage and finish reason mapping, rejection of bodies without `message`.
- `cargo fmt --check`, clippy with `-D warnings`, and `cargo test` pass.

## Tasks
- [x] Write `docs/adr/006-circuit-breaker-failover.md`.
- [x] Implement per-provider circuit breaker with sliding failure window. *(Breaker is per-provider once an adapter exists to own one; wiring is pending the chat handler.)*
- [x] Implement response normalization across OpenAI, Anthropic, and Ollama. *(Anthropic and Ollama to OpenAI format; OpenAI responses already match the target shape.)*
