# ADR-002: Dual-Layer Caching (L1 Exact Redis -> L2 Semantic Qdrant)

<!-- AGENT_STATUS: id=ADR-002 status=DONE done=3 total=3 pct=100% -->
**Progress:** `[██████████] 100% (3/3)`

## Status
Accepted

## Context
Exact-match caching is cheap but misses paraphrased prompts. Semantic caching catches more hits but needs an embedding call and a vector search, so it should run only when the cheaper layer misses.

## Decision
Check an L1 SHA-256 exact match in Redis before running local embeddings and the Qdrant L2 search. Scope both layers strictly by `tenant_id`, `model`, and `temperature`. L2 runs only when `temperature <= 0.2`, with a per-tenant similarity threshold (default `0.92`).

## Cache Key Schema
- L1 key: `watergate:l1:` + `sha256(canonical_json({tenant_id, model, temperature, messages, options}))`. `options` holds every other output-affecting request parameter (`tools`, `response_format`, `max_tokens`, `top_p`, `seed`, `n`, and similar). Object keys are sorted recursively, so client key order does not change the key. Temperature is hashed as a JSON number.
- L2 point ID: the first 64 bits of the same SHA-256 hex digest, so re-inserting a prompt overwrites its point.
- `options_hash`: `sha256(canonical_json(options))`, stored in the L2 payload and used as a filter, so L2 scopes by options the same way L1 does. Messages are excluded because the vector already represents them.
- L2 payload: `tenant_id`, `model`, `temperature`, `options_hash`, `response`, `expires_at` (Unix seconds). Filters match `tenant_id`, `model` and `options_hash` as keywords, `temperature` as an exact numeric range, and skip points where `expires_at` has passed. `tenant_id`, `model` and `options_hash` have keyword payload indexes, created with the collection.

## Implementation Decisions
| # | Decision | Choice | Status |
|---|----------|--------|--------|
| 1 | L1 TTL | 24 hours, set by the caller through `ExactCache::connect` | Chosen; configurable later via `config.yaml` |
| 1a | Redis client timeouts | 50 ms response, 100 ms connection, one retry; connection is lazy, so startup does not wait for Redis | Chosen (fail-safe bound, not a latency target) |
| 1b | Qdrant client timeouts | 100 ms request and connection for reads and writes; 5 s for collection setup, which also waits until the collection reports Green. Both clients skip the client/server version check at build time, which otherwise blocks the calling thread | Chosen (fail-safe bounds, not latency targets). The version-mismatch warning is dropped. |
| 1c | Output-affecting parameters | Hashed into the L1 key and into the L2 `options_hash` filter | Chosen |
| 1d | Collection setup | `ensure_collection` is idempotent under concurrent callers. Every call waits for Green and then creates the payload indexes. Qdrant accepts repeated index creation, so a crash between steps is repaired on the next start | Chosen |
| 2 | L2 TTL | 1 hour by default (`DEFAULT_TTL_SECONDS`), enforced at read time through `expires_at` | Chosen |
| 3 | Temperature check for L2 (`<= 0.2`) | Enforced by the caller, not inside `SemanticCache` | Chosen; wired when the chat handler exists |
| 4 | Similarity threshold | Passed per call as `min_score`; default `0.92` lives with the caller | Chosen |
| 5 | Embedding source | Vectors are passed in; the embedder is ADR-003 | Depends on ADR-003 |
| 6 | Collection dimensions | Passed to `ensure_collection`; startup mismatch check is ADR-003 task 3 | Depends on ADR-003 |
| 7 | Cache outage | A failed read counts as a miss and the request goes upstream; a failed write is logged and ignored | Chosen (`read_or_miss`, `write_or_log`) |

## Open Questions
- Expired L2 points are filtered out on read but not deleted. A periodic cleanup is still needed to bound storage.
- The timeouts are upper bounds that keep a stalled cache from delaying a request. They are not measured against the PRD targets (L1 hit `< 5 ms` p95, L2 hit `< 35 ms` p95) yet, and an L2 search slower than 100 ms is treated as a miss.
- L2 needs an embedding from ADR-003, which the L1 miss path does not provide. If Redis is down, the request path must still decide whether to compute the embedding for L2.

## Consequences
- Cross-tenant leakage is prevented by construction: every L1 key and every L2 search includes the tenant, and the L2 search filters on it.
- Semantic hits are returned only when the caller sends low-temperature requests, so creative output is never served from cache.
- Once wired, a Redis or Qdrant outage will not fail a request: reads fall back to the upstream provider.
- Both layers are implemented but not yet wired into an HTTP handler, because the chat endpoint is part of Milestone 1.

## Verification
- Unit tests (`src/cache/exact.rs`): key ignores object key order; key changes with tenant, model, temperature, messages, and options; `options_hash` ignores object key order.
- Integration tests (`tests/cache_integration.rs`) against `docker compose up -d redis qdrant`:
  - L1 returns a value only for the same tenant, model, temperature, and options.
  - L2 returns a stored response for a similar vector in the same scope, and nothing for another tenant, model, temperature, or options.
  - L2 ignores points whose TTL has passed.
  - A hung Redis or Qdrant (accepts the connection, never answers) produces a miss in under 1 second.
  - Two concurrent `ensure_collection` calls both succeed.
- Unit tests (`src/cache/mod.rs`): a read failure becomes a miss, a hit passes through, and a write failure is logged without panicking.

## Tasks
- [x] Write `docs/adr/002-dual-layer-cache.md` defining cache key schema and TTLs.
- [x] Implement L1 Redis exact cache with deterministic JSON canonicalization.
- [x] Implement L2 Qdrant vector lookup with metadata payload filters.
