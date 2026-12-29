# ADR-003: Tunable Local Embedding Model (`fastembed-rs` / ONNX)

<!-- AGENT_STATUS: id=ADR-003 status=IN_PROGRESS done=1 total=4 pct=25% -->
**Progress:** `[██░░░░░░░░] 25% (1/4)`

## Status
Accepted

## Context
Semantic caching needs an embedding for every low-temperature prompt. Calling an external embedding API adds latency, cost, and a network dependency to the cache path.

## Decision
Run a local ONNX embedding model through `fastembed-rs` behind a Rust `Embedder` trait. The model name, vector dimensions (Matryoshka truncation), thread count, and similarity threshold come from `config.yaml`. Candidate models: `bge-small-en-v1.5` and `nomic-embed-text-v2`.

## Consequences
- No PyTorch dependency; inference runs on CPU in-process or in a sidecar.
- Swapping models can change vector dimensions. A startup check must compare the collection dimension with the configured model and refuse to start on mismatch.
- Embedding latency and RAM must be measured on the target hardware before a model is chosen.

## Tasks
- [x] Write `docs/adr/003-local-embeddings.md` comparing local ONNX vs. external API embeddings.
- [ ] Define `Embedder` trait and implement `FastEmbedAdapter` with configurable model + CPU threads.
- [ ] Add collection dimension auto-check on startup (prevent Qdrant dimension mismatch on model swap).
- [ ] Benchmark CPU embedding latency and RAM usage across 2 candidate models.
