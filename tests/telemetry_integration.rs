use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use sqlx::{postgres::PgPoolOptions, PgPool};
use watergate::{
    budget::BudgetTracker,
    telemetry::usage_writer::{self, UsageRecord, WriterSettings},
};

const WAIT_LIMIT: Duration = Duration::from_secs(5);

fn database_url() -> String {
    std::env::var("DATABASE_URL").expect("DATABASE_URL is set; see README for the local postgres")
}

fn redis_url() -> String {
    std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".into())
}

fn unique_tenant() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "telemetry-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

async fn setup_tenant(tenant_id: &str) -> PgPool {
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(&database_url())
        .await
        .expect("postgres is reachable; run `docker compose up -d postgres`");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations apply");
    sqlx::query("INSERT INTO tenants (id, monthly_budget_micro_usd) VALUES ($1, 1000000)")
        .bind(tenant_id)
        .execute(&pool)
        .await
        .expect("test tenant is created");
    pool
}

async fn cleanup(pool: &PgPool, tenant_id: &str) {
    sqlx::query("DELETE FROM usage_logs WHERE tenant_id = $1")
        .bind(tenant_id)
        .execute(pool)
        .await
        .expect("test usage rows are removed");
    sqlx::query("DELETE FROM tenants WHERE id = $1")
        .bind(tenant_id)
        .execute(pool)
        .await
        .expect("test tenant is removed");
}

fn usage(tenant_id: &str, cost_micro_usd: i64) -> UsageRecord {
    UsageRecord {
        tenant_id: tenant_id.to_owned(),
        model: "test-model".into(),
        prompt_tokens: 10,
        completion_tokens: 20,
        cost_micro_usd,
    }
}

async fn logged_rows(pool: &PgPool, tenant_id: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM usage_logs WHERE tenant_id = $1")
        .bind(tenant_id)
        .fetch_one(pool)
        .await
        .expect("usage rows can be counted")
}

async fn wait_for_rows(pool: &PgPool, tenant_id: &str, expected: i64) {
    let started = Instant::now();
    while logged_rows(pool, tenant_id).await < expected {
        assert!(
            started.elapsed() < WAIT_LIMIT,
            "usage rows were not flushed in time"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn settings(batch_size: usize) -> WriterSettings {
    WriterSettings {
        capacity: 16,
        batch_size,
        flush_interval: Duration::from_millis(50),
    }
}

#[tokio::test]
async fn writer_persists_batches_and_updates_the_budget_counter() {
    let tenant = unique_tenant();
    let pool = setup_tenant(&tenant).await;
    let budget = BudgetTracker::connect(&redis_url())
        .await
        .expect("redis is reachable; run `docker compose up -d redis`");
    let (sender, _writer) = usage_writer::spawn(pool.clone(), budget.clone(), settings(2));

    for cost in [100, 200, 300] {
        assert!(sender.record(usage(&tenant, cost)));
    }
    wait_for_rows(&pool, &tenant, 3).await;

    assert_eq!(logged_rows(&pool, &tenant).await, 3);
    assert!(budget.is_within_budget(&tenant, 601).await.unwrap());
    assert!(!budget.is_within_budget(&tenant, 600).await.unwrap());

    cleanup(&pool, &tenant).await;
}

#[tokio::test]
async fn record_drops_usage_when_the_writer_has_stopped() {
    let tenant = unique_tenant();
    let pool = setup_tenant(&tenant).await;
    let budget = BudgetTracker::connect(&redis_url())
        .await
        .expect("redis is reachable; run `docker compose up -d redis`");
    let (sender, writer) = usage_writer::spawn(pool.clone(), budget, settings(10));
    writer.abort();
    let _ = writer.await;

    assert!(!sender.record(usage(&tenant, 100)));
    assert_eq!(sender.dropped(), 1);
    assert_eq!(logged_rows(&pool, &tenant).await, 0);

    cleanup(&pool, &tenant).await;
}

#[tokio::test]
async fn sync_from_postgres_replaces_the_counter_with_the_stored_total() {
    let tenant = unique_tenant();
    let pool = setup_tenant(&tenant).await;
    let budget = BudgetTracker::connect(&redis_url())
        .await
        .expect("redis is reachable; run `docker compose up -d redis`");
    budget
        .add(&tenant, 50)
        .await
        .expect("redis accepts the increment");
    sqlx::query(
        "INSERT INTO usage_logs (tenant_id, model, prompt_tokens, completion_tokens, cost_micro_usd) VALUES ($1, 'test-model', 1, 1, 700)",
    )
    .bind(&tenant)
    .execute(&pool)
    .await
    .expect("usage row is inserted");

    budget
        .sync_from_postgres(&pool)
        .await
        .expect("sync reads postgres and writes redis");

    assert!(!budget.is_within_budget(&tenant, 700).await.unwrap());
    assert!(budget.is_within_budget(&tenant, 701).await.unwrap());

    cleanup(&pool, &tenant).await;
}

#[tokio::test]
async fn writer_keeps_accepting_records_when_postgres_is_unreachable() {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(200))
        .connect_lazy("postgres://gateway@127.0.0.1:1/gateway")
        .expect("connection string is well-formed");
    let budget = BudgetTracker::connect(&redis_url())
        .await
        .expect("redis is reachable; run `docker compose up -d redis`");
    let (sender, writer) = usage_writer::spawn(pool, budget, settings(1));

    assert!(sender.record(usage("tenant-unreachable", 100)));
    tokio::time::sleep(Duration::from_secs(2)).await;

    assert!(!writer.is_finished());
    assert_eq!(sender.dropped(), 0);
    writer.abort();
}
