<p align="center">
  <img src="docs/assets/watergate-icon.svg" width="128" alt="WaterGate icon: a gate with water flowing through it and a Rust crab">
</p>

# WaterGate

An OpenAI-compatible reverse proxy in Rust (`axum` + `tokio`) that sits in front of LLM providers, with dual-layer caching, per-tenant rate limits and budgets, and circuit-breaker failover.

The full product requirements live in [docs/PRD.md](docs/PRD.md). Progress against the milestones is tracked in [PROGRESS.md](PROGRESS.md).

## Status

Initial scaffold only: project layout, config loading, graceful shutdown, `/healthz`, and the local docker-compose stack. The chat completions API, caching, providers and governance are not implemented yet.

## Quickstart

```bash
cp config.example.yaml config.yaml
cargo run
curl http://127.0.0.1:8080/healthz
```

Run the supporting stack (Redis, Qdrant, Postgres, Prometheus, Grafana) and the gateway container:

```bash
export POSTGRES_PASSWORD=<choose-a-local-password>
docker compose up --build
```

## Tests

Integration tests need Postgres, Redis and Qdrant running. `docker compose` reads the whole file, so set `POSTGRES_PASSWORD` first even though only Redis and Qdrant are started:

```bash
export POSTGRES_PASSWORD=<choose-a-local-password>
docker compose up -d postgres redis qdrant
export DATABASE_URL=postgres://gateway:${POSTGRES_PASSWORD}@127.0.0.1:5432/gateway
cargo test
```

## Configuration

The gateway reads its config file from the path in `GATEWAY_CONFIG` (default `config.yaml`). Start from [config.example.yaml](config.example.yaml). The Postgres connection string is read from the environment variable named in `database.url_env` (default `DATABASE_URL`). Secrets such as provider API keys must come from environment variables or a secrets manager, never from the config file.
