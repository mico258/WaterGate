# ADR-005: SSE Streaming Pass-Through & Async Cache Teeing

<!-- AGENT_STATUS: id=ADR-005 status=DONE done=3 total=3 pct=100% -->
**Progress:** `[██████████] 100% (3/3)`

## Status
Accepted

## Context
Streaming clients expect the first token quickly. Caching a streamed response requires the full text, which only exists after the stream ends.

## Decision
Forward upstream SSE chunks to the client immediately. In the same pass, parse the events and accumulate the text and token usage. When the `data: [DONE]` event arrives, hand the assembled result to a completion callback, which writes it to the L1/L2 cache and Postgres asynchronously.

## Consequences
- Time to first token is unchanged apart from the tee's own cost. Measured at about 1 µs in-process, far below the 2 ms target.
- A stream that ends without `[DONE]`, for example because the client disconnected, never calls the callback. Such partial responses are not cached.
- Token usage is only available when the upstream sends a `usage` object in the stream. OpenAI requires `stream_options.include_usage` to send it.

## Implementation Decisions
| # | Decision | Choice | Status |
|---|----------|--------|--------|
| 1 | Pass-through | Each upstream chunk is yielded unchanged, as soon as it is received | Chosen |
| 2 | Parsing | SSE lines are buffered across chunk boundaries. Only `data:` lines are parsed. Malformed JSON events are skipped. | Chosen |
| 3 | Text assembly | `choices[0].delta.content` fragments are concatenated in order | Chosen |
| 4 | Usage | The last `usage` object in the stream is kept (`prompt_tokens`, `completion_tokens`, `total_tokens`) | Chosen |
| 5 | Completion trigger | Only `data: [DONE]` calls the callback, once. Streams that end without it are not reported as complete. | Chosen |
| 6 | Partial responses | Not cached | Chosen |
| 7 | Accumulator size | Unbounded. A very long response is held in memory until `[DONE]`. | **Open:** add a cap, or stop accumulating past it, before production |
| 8 | Module location | `src/providers/stream_tee.rs`, as in the PRD layout. The adapters for OpenAI, Anthropic and Ollama are not written yet. | Chosen |

## Open Questions
- Accumulator cap (decision 7).
- Whether the gateway should set `stream_options.include_usage` on upstream requests, so usage is always available for budget accounting. The chat handler will decide this.
- The tee is not yet wired into an HTTP response or the cache, because the chat handler does not exist yet.

## Benchmark
`examples/sse_tee_benchmark.rs`, release build, current-thread runtime, in-memory upstream of 2,000 SSE events, 1,000 runs:

| Measurement | Raw stream | Through tee |
|-------------|------------|-------------|
| Time to first chunk (p50 / p95 / p99) | 41 ns / 42 ns / 42 ns | 1.21 µs / 1.25 µs / 1.58 µs |
| Per chunk, drained (p50) | 1.6 ns | 373 ns |

These numbers exclude network I/O and the real upstream, so they measure only the tee's cost.

## Verification
- Unit tests (`src/providers/stream_tee.rs`):
  - Chunks are forwarded unchanged; text and usage are collected; the callback fires on `[DONE]`.
  - Events split across chunk boundaries are reassembled.
  - No callback without `[DONE]`.
  - Comments and malformed events are ignored.

## Tasks
- [x] Write `docs/adr/005-sse-streaming-tee.md`.
- [x] Implement `Stream` wrapper that yields chunks immediately and collects full text + token usage.
- [x] Verify TTFT overhead is `< 2ms` on streamed responses. *(Measured in-process at about 1.2 µs; the end-to-end check needs the real upstream.)*
