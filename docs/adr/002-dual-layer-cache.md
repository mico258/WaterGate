# ADR-002: Dual-Layer Caching (L1 Exact Redis -> L2 Semantic Qdrant)

<!-- AGENT_STATUS: id=ADR-002 status=IN_PROGRESS done=1 total=3 pct=33% -->
**Progress:** `[███░░░░░░░] 33% (1/3)`

## Status
Accepted

## Context
Exact-match caching is cheap but misses paraphrased prompts. Semantic caching catches more hits but needs an embedding call and a vector search, so it should run only when the cheaper layer misses.

## Decision
Check an L1 SHA-256 exact match in Redis before running local embeddings and the Qdrant L2 search. Scope both layers strictly by `tenant_id`, `model`, and `temperature`. L2 runs only when `temperature <= 0.2`, with a per-tenant similarity threshold (default `0.92`).

## Cache Key Schema
- L1 key: `sha256(canonical_json({tenant_id, model, temperature, messages}))`, with deterministic key ordering.
- L2 payload filters: `tenant_id`, `model`, `temperature`.

## Open Questions
- TTL values for L1 and L2 entries are not yet chosen. Decide before the Redis implementation starts.

## Consequences
- Cross-tenant leakage is prevented by construction, because every lookup includes the tenant in its key and filters.
- Semantic hits are returned only for low-temperature requests, so creative output is never served from cache.

## Tasks
- [x] Write `docs/adr/002-dual-layer-cache.md` defining cache key schema and TTLs. *(Key schema is defined; TTLs are open.)*
- [ ] Implement L1 Redis exact cache with deterministic JSON canonicalization.
- [ ] Implement L2 Qdrant vector lookup with metadata payload filters.
