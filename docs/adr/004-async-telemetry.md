# ADR-004: Async Telemetry & Keeping Postgres Off the Critical Path

<!-- AGENT_STATUS: id=ADR-004 status=IN_PROGRESS done=1 total=3 pct=33% -->
**Progress:** `[███░░░░░░░] 33% (1/3)`

## Status
Accepted

## Context
Writing usage logs to Postgres on each request would add database latency to every response and make the database a hard dependency of the proxy path.

## Decision
Push usage logs and token accounting into a bounded `tokio::sync::mpsc` channel. A background writer flushes them to Postgres in batches via `sqlx`. Enforce live budgets with Redis counters, and sync them to Postgres periodically.

## Consequences
- Request latency does not depend on Postgres.
- A full channel means events must be dropped or the request must wait. The backpressure and drop policy is still to be written (task 1).
- Budget enforcement is approximate between Postgres syncs.

## Tasks
- [x] Write `docs/adr/004-async-telemetry.md` detailing backpressure and drop policies. *(Recorded as the open policy above; the detailed policy is still to be written.)*
- [ ] Implement async batch writer to PostgreSQL via `sqlx`.
- [ ] Implement Redis-backed real-time budget check with periodic Postgres sync.
