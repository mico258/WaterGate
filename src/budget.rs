use std::time::Duration;

use anyhow::Result;
use chrono::{Datelike, Utc};
use redis::{aio::ConnectionManager, AsyncCommands};
use sqlx::PgPool;
use tokio::task::JoinHandle;

const SPEND_TTL_SECONDS: u64 = 40 * 24 * 60 * 60;

#[derive(Clone)]
pub struct BudgetTracker {
    connection: ConnectionManager,
}

impl BudgetTracker {
    pub async fn connect(url: &str) -> Result<Self> {
        let connection = redis::Client::open(url)?.get_connection_manager().await?;
        Ok(Self { connection })
    }

    pub async fn add(&self, tenant_id: &str, micro_usd: i64) -> Result<()> {
        let mut connection = self.connection.clone();
        let key = spend_key(tenant_id);
        redis::pipe()
            .incr(&key, micro_usd)
            .ignore()
            .expire(&key, SPEND_TTL_SECONDS as i64)
            .ignore()
            .query_async::<()>(&mut connection)
            .await?;
        Ok(())
    }

    pub async fn is_within_budget(&self, tenant_id: &str, limit_micro_usd: i64) -> Result<bool> {
        let mut connection = self.connection.clone();
        let spent: Option<i64> = connection.get(spend_key(tenant_id)).await?;
        Ok(spent.unwrap_or(0) < limit_micro_usd)
    }

    pub async fn sync_from_postgres(&self, pool: &PgPool) -> Result<()> {
        let month_start = Utc::now()
            .date_naive()
            .with_day(1)
            .expect("day 1 exists in every month")
            .and_hms_opt(0, 0, 0)
            .expect("midnight exists")
            .and_utc();
        let totals: Vec<(String, i64)> = sqlx::query_as(
            "SELECT tenant_id, COALESCE(SUM(cost_micro_usd), 0)::BIGINT FROM usage_logs WHERE created_at >= $1 GROUP BY tenant_id",
        )
        .bind(month_start)
        .fetch_all(pool)
        .await?;
        let mut connection = self.connection.clone();
        for (tenant_id, total) in totals {
            connection
                .set_ex::<_, _, ()>(spend_key(&tenant_id), total, SPEND_TTL_SECONDS)
                .await?;
        }
        Ok(())
    }
}

pub fn spawn_periodic_sync(
    tracker: BudgetTracker,
    pool: PgPool,
    interval: Duration,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.tick().await;
        loop {
            ticker.tick().await;
            if let Err(error) = tracker.sync_from_postgres(&pool).await {
                tracing::warn!(%error, "budget sync from postgres failed; will retry");
            }
        }
    })
}

fn spend_key(tenant_id: &str) -> String {
    let month = Utc::now().format("%Y%m");
    format!("watergate:spend:{tenant_id}:{month}")
}
