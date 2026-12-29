# ADR-004: Async Telemetry & Keeping Postgres Off the Critical Path

<!-- AGENT_STATUS: id=ADR-004 status=DONE done=3 total=3 pct=100% -->
**Progress:** `[██████████] 100% (3/3)`

## Status
Accepted

## Context
Writing usage logs to Postgres on each request would add database latency to every response and make the database a hard dependency of the proxy path. Budget enforcement also needs a check that is fast enough to run before every upstream call.

## Decision
Push usage records into a bounded `tokio::sync::mpsc` channel. A background writer flushes them to Postgres in batches via `sqlx`. Budgets are checked against Redis counters, which are incremented after each batch commits and rebuilt from Postgres at startup and periodically.

## Consequences
- Request latency does not depend on Postgres. Recording usage is a non-blocking `try_send`.
- Postgres is the source of truth for spend. Redis holds a derived counter that can lag by one flush interval.
- A full channel drops the record and increments a counter. Losing a record means under-counting spend until the next sync rebuilds the total from Postgres.

## Implementation Decisions
| # | Decision | Choice | Status |
|---|----------|--------|--------|
| 1 | Channel capacity | 10,000 records, set by `WriterSettings` | Chosen; defaults to be applied when the chat handler spawns the writer |
| 2 | Flush policy | Flush at 500 records or every 1 s, whichever comes first | Chosen; the writer takes these as settings |
| 3 | Backpressure policy | `try_send`; a full or closed channel drops the record and increments `UsageSender::dropped()` | Chosen |
| 4 | Database failure | A failed batch insert is retried up to 3 times with 200 ms then 400 ms backoff. If all attempts fail, the batch is logged at error level with its row count and dropped. The request path is never failed or delayed. | Chosen. **Open:** a Postgres outage longer than about 600 ms still loses billing records. A spill file or retry queue is needed before production. |
| 5 | Budget source of truth | Postgres `usage_logs`; the Redis counter is derived from it | Chosen |
| 6 | Budget counter update | `INCRBY` by the batch's cost after its insert commits | Chosen |
| 7 | Budget rebuild | `SET` each tenant's current-month total from Postgres at startup and every 5 minutes | Chosen |
| 8 | Budget key | `watergate:spend:{tenant_id}:{YYYYMM}` in micro-USD, expiring after 40 days | Chosen |
| 9 | Money unit | Integer micro-USD in `BIGINT` columns; no floats | Chosen |
| 10 | Schema scope | `tenants` (with `monthly_budget_micro_usd`) and `usage_logs` in `0001_init_control_plane.sql`. `api_keys` is Milestone 4 item 1. | Chosen |
| 11 | Database credentials | Read from the environment variable named in `database.url_env` (`DATABASE_URL`), never from the config file | Chosen |
| 12 | Query checking | Runtime queries; compile-time checked `sqlx` macros are deferred | Chosen |
| 13 | Startup | Requires Postgres to be reachable and migrations to apply, in addition to Redis, the embedding model and Qdrant | Chosen |

## Open Questions
- Database outages longer than the retry window still drop records (decision 4). A spill file or retry queue is needed before production.
- Between a batch insert and its counter update, the Redis value can be briefly stale. A sync that reads Postgres in that window can count one batch twice until the next sync. The counter corrects itself at the next sync, and the error is in the safe direction for enforcement.
- The chat handler does not exist yet, so nothing records usage or checks the budget. The request path must call `is_within_budget` before the upstream call and `UsageSender::record` after it.

## Consequences of Scope
- The writer and the budget sync are tested in isolation against real Postgres and Redis. Startup runs the migrations and the first budget sync, and it starts the periodic sync task. The writer is not spawned at startup yet, because nothing produces usage records.

## Verification
- Unit tests (`src/telemetry/usage_writer.rs`): retry returns the first success, and stops after the last attempt.
- Integration tests (`tests/telemetry_integration.rs`), with `DATABASE_URL` set and `docker compose up -d postgres redis`:
  - Batches are written to `usage_logs`, and the Redis budget counter reflects their cost.
  - A record sent after the writer has stopped is dropped and counted.
  - `sync_from_postgres` replaces the Redis counter with the stored month total.
  - With Postgres unreachable, the writer keeps running, `record` still accepts usage, and nothing is counted as dropped.
- Startup with Postgres, Redis, Qdrant and the embedding model all up: `/healthz` returns 200.

## Tasks
- [x] Write `docs/adr/004-async-telemetry.md` detailing backpressure and drop policies.
- [x] Implement async batch writer to PostgreSQL via `sqlx`.
- [x] Implement Redis-backed real-time budget check with periodic Postgres sync.
