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
- L2 payload: `tenant_id`, `model`, `temperature`, `response`. Filters match `tenant_id` and `model` as keywords and `temperature` as an exact numeric range.

## Implementation Decisions
| # | Decision | Choice | Status |
|---|----------|--------|--------|
| 1 | L1 TTL | 24 hours, set by the caller through `ExactCache::connect` | Chosen; configurable later via `config.yaml` |
| 2 | L2 TTL | No expiry; Qdrant points persist until the collection is dropped | **Open:** needs a retention policy before production |
| 3 | Temperature check for L2 (`<= 0.2`) | Enforced by the caller, not inside `SemanticCache` | Chosen; wired when the chat handler exists |
| 4 | Similarity threshold | Passed per call as `min_score`; default `0.92` lives with the caller | Chosen |
| 5 | Embedding source | Vectors are passed in; the embedder is ADR-003 | Depends on ADR-003 |
| 6 | Collection dimensions | Passed to `ensure_collection`; startup mismatch check is ADR-003 task 3 | Depends on ADR-003 |
| 7 | Partial L2 failure | Errors surface to the caller; no fallback inside the cache | Chosen; handled in the request path |

## Open Questions
- L2 retention: whether semantic entries should expire, and after how long.
- Whether the request path should treat a Redis or Qdrant outage as a miss, so the upstream call still succeeds.

## Consequences
- Cross-tenant leakage is prevented by construction: every L1 key and every L2 search includes the tenant, and the L2 search filters on it.
- Semantic hits are returned only when the caller sends low-temperature requests, so creative output is never served from cache.
- Both layers are implemented but not yet wired into an HTTP handler, because the chat endpoint is part of Milestone 1.

## Verification
- Unit tests (`src/cache/exact.rs`): key ignores object key order; key changes with tenant, model, temperature, and messages.
- Integration tests (`tests/cache_integration.rs`) against `docker compose up -d redis qdrant`:
  - L1 returns a value only for the same tenant, model, and temperature.
  - L2 returns a stored response for a similar vector in the same scope, and nothing for another tenant or temperature.

## Tasks
- [x] Write `docs/adr/002-dual-layer-cache.md` defining cache key schema and TTLs.
- [x] Implement L1 Redis exact cache with deterministic JSON canonicalization.
- [x] Implement L2 Qdrant vector lookup with metadata payload filters.
