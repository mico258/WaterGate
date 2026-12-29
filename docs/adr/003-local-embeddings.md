# ADR-003: Tunable Local Embedding Model (`fastembed-rs` / ONNX)

<!-- AGENT_STATUS: id=ADR-003 status=DONE done=4 total=4 pct=100% -->
**Progress:** `[██████████] 100% (4/4)`

## Status
Accepted

## Context
Semantic caching needs an embedding for every low-temperature prompt. Calling an external embedding API adds latency, cost, and a network dependency to the cache path.

## Decision
Run a local ONNX embedding model through `fastembed-rs` behind a Rust `Embedder` trait. The model name and CPU thread count come from `config.yaml`. Startup requires Redis, the embedding model, and Qdrant to be up, and refuses to run against a Qdrant collection with a different vector size.

## Consequences
- No PyTorch dependency; inference runs on CPU in-process.
- Swapping models can change vector dimensions. Startup checks the collection's vector size against the configured model and fails on mismatch, so a swap needs a new collection name.
- The embedding engine is synchronous and serialized behind a mutex. Callers on the async request path must run `embed` on a blocking thread.

## Implementation Decisions
| # | Decision | Choice | Status |
|---|----------|--------|--------|
| 1 | Candidate models | `bge-small-en-v1.5` (384 dims) and `nomic-embed-text-v1.5` (768 dims). The PRD's `nomic-embed-text-v2` is not in `fastembed` 8.1.2, so the PRD now names v1.5. | Chosen |
| 2 | Config surface | `embedding.model` (`bge-small-en-v1.5` or `nomic-embed-text-v1.5`), `embedding.threads`, and `redis.url` for the startup PING | Chosen |
| 3 | CPU threads | 2, matching the 2 vCPU target | Chosen |
| 4 | Dimensions source | The embedding model's own output size, read after it loads | Chosen |
| 5 | Startup behaviour on mismatch | Fail with an error naming the collection | Chosen |
| 6 | Startup when a dependency is down | Startup fails unless Redis, the embedding model and Qdrant are all up. The gateway does not listen until they are. | Chosen |
| 9 | Startup order | Redis PING, then embedding model load, then Qdrant collection check (dimensions and Green), then bind the port | Chosen |
| 7 | Matryoshka truncation | Not implemented. Dimensions are fixed per model. | Deferred |
| 8 | Model cache location | `fastembed` default, `.fastembed_cache/` in the working directory, git-ignored | Chosen |

## Benchmark
Release build of `examples/embedding_benchmark.rs`, 2 threads, one model per process, 10 warm-up and 200 measured single-sentence embeddings from five short prompts, on the developer Mac (arm64, macOS 26.5).

| Model | Dims | Load (cached) | RSS after load | RSS after embed | p50 | p95 | p99 |
|-------|------|---------------|----------------|-----------------|-----|-----|-----|
| `bge-small-en-v1.5` | 384 | 0.9 s | 604 MB | 393 MB | 10.7 ms | 12.1 ms | 12.9 ms |
| `nomic-embed-text-v1.5` | 768 | 1.3 s | 1.40 GB | 731 MB | 20.2 ms | 22.1 ms | 24.0 ms |

Caveats:
- RSS varies between runs. The first `bge` run measured 306 MB after load, and the second measured 604 MB. Treat these numbers as ranges.
- The first run downloads the model weights, so load time was 25 s for `bge` and 45 s for `nomic`.
- The PRD memory ceiling excludes model weights in RAM. These figures include the ONNX runtime and the model, so they are not directly comparable to that ceiling.
- The L2 target is under 35 ms p95 for the whole semantic lookup. Embedding alone takes 12 ms with `bge` and 22 ms with `nomic`, so `nomic` leaves little room for the Qdrant search on CPU.
- The benchmark has not been run on the 2 vCPU / 2 GB container target yet.

Build note: `profile.release` with `lto = true` fails to link on this Mac, because the ONNX Runtime CoreML objects need a symbol that the LTO link does not provide. The benchmark was built with `cargo build --release --config profile.release.lto=false --example embedding_benchmark`. Resolve this before building release artifacts for Docker.

## Verification
- Unit tests (`src/config.rs`): full config parses; `nomic` model name parses; unknown model names are rejected.
- Integration tests (`tests/embedding_integration.rs`): `bge-small` returns a finite 384-dimension vector; the same text returns the same vector.
- Integration test (`tests/cache_integration.rs`): `ensure_collection` rejects a collection whose vector size differs from the requested one.

## Tasks
- [x] Write `docs/adr/003-local-embeddings.md` comparing local ONNX vs. external API embeddings.
- [x] Define `Embedder` trait and implement `FastEmbedAdapter` with configurable model + CPU threads.
- [x] Add collection dimension auto-check on startup (prevent Qdrant dimension mismatch on model swap).
- [x] Benchmark CPU embedding latency and RAM usage across 2 candidate models.
