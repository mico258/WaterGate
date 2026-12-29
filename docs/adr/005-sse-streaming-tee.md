# ADR-005: SSE Streaming Pass-Through & Async Cache Teeing

<!-- AGENT_STATUS: id=ADR-005 status=IN_PROGRESS done=1 total=3 pct=33% -->
**Progress:** `[███░░░░░░░] 33% (1/3)`

## Status
Accepted

## Context
Streaming clients expect the first token quickly. Caching a streamed response requires the full text, which only exists after the stream ends.

## Decision
Forward upstream SSE chunks to the client immediately. In the same pass, copy each chunk into an accumulator. After `[DONE]`, write the assembled response and token usage to L1/L2 cache and Postgres asynchronously.

## Consequences
- Time to first token is almost unchanged; the target is under 2 ms of added TTFT.
- A client that disconnects mid-stream produces an incomplete response. The rule for whether to cache partial responses is not yet decided.

## Tasks
- [x] Write `docs/adr/005-sse-streaming-tee.md`.
- [ ] Implement `Stream` wrapper that yields chunks immediately and collects full text + token usage.
- [ ] Verify TTFT overhead is `< 2ms` on streamed responses.
