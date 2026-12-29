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
- L1 key: `watergate:l1:` + `sha256(canonical_json({tenant_id, model, temperature, messages}))`. Object keys are sorted recursively, so client key order does not change the key. Temperature is hashed as a JSON number.
- L2 point ID: the first 64 bits of the same SHA-256 hex digest, so re-inserting a prompt overwrites its point.
- L2 payload: `tenant_id`, `model`, `temperature`, `response`, `expires_at` (Unix seconds). Filters match `tenant_id` and `model` as keywords, `temperature` as an exact numeric range, and skip points where `expires_at` has passed.

## Implementation Decisions
| # | Decision | Choice | Status |
|---|----------|--------|--------|
| 1 | L1 TTL | 24 hours, set by the caller through `ExactCache::connect` | Chosen; configurable later via `config.yaml` |
| 2 | L2 TTL | 1 hour by default (`DEFAULT_TTL_SECONDS`), enforced at read time through `expires_at` | Chosen |
| 3 | Temperature check for L2 (`<= 0.2`) | Enforced by the caller, not inside `SemanticCache` | Chosen; wired when the chat handler exists |
| 4 | Similarity threshold | Passed per call as `min_score`; default `0.92` lives with the caller | Chosen |
| 5 | Embedding source | Vectors are passed in; the embedder is ADR-003 | Depends on ADR-003 |
| 6 | Collection dimensions | Passed to `ensure_collection`; startup mismatch check is ADR-003 task 3 | Depends on ADR-003 |
| 7 | Cache outage | A failed read counts as a miss and the request goes upstream; a failed write is logged and ignored | Chosen (`read_or_miss`, `write_or_log`) |

## Open Questions
- Expired L2 points are filtered out on read but not deleted. A periodic cleanup is still needed to bound storage.
- L2 needs an embedding from ADR-003, which the L1 miss path does not provide. If Redis is down, the request path must still decide whether to compute the embedding for L2.

## Consequences
- Cross-tenant leakage is prevented by construction: every L1 key and every L2 search includes the tenant, and the L2 search filters on it.
- Semantic hits are returned only when the caller sends low-temperature requests, so creative output is never served from cache.
- Once wired, a Redis or Qdrant outage will not fail a request: reads fall back to the upstream provider.
- Both layers are implemented but not yet wired into an HTTP handler, because the chat endpoint is part of Milestone 1.

## Verification
- Unit tests (`src/cache/exact.rs`): key ignores object key order; key changes with tenant, model, temperature, and messages.
- Integration tests (`tests/cache_integration.rs`) against `docker compose up -d redis qdrant`:
  - L1 returns a value only for the same tenant, model, and temperature.
  - L2 returns a stored response for a similar vector in the same scope, and nothing for another tenant or temperature.
  - L2 ignores points whose TTL has passed.
- Unit tests (`src/cache/mod.rs`): a read failure becomes a miss, a hit passes through, and a write failure is logged without panicking.

## Tasks
- [x] Write `docs/adr/002-dual-layer-cache.md` defining cache key schema and TTLs.
- [x] Implement L1 Redis exact cache with deterministic JSON canonicalization.
- [x] Implement L2 Qdrant vector lookup with metadata payload filters.
