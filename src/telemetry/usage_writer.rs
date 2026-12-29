use std::{
    fmt::Display,
    future::Future,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};

use sqlx::{PgPool, Postgres, QueryBuilder};
use tokio::{
    sync::mpsc::{self, error::TrySendError},
    task::JoinHandle,
};

use crate::budget::BudgetTracker;

const INSERT_ATTEMPTS: u32 = 3;
const INSERT_BACKOFF: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageRecord {
    pub tenant_id: String,
    pub model: String,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cost_micro_usd: i64,
}

#[derive(Clone)]
pub struct UsageSender {
    sender: mpsc::Sender<UsageRecord>,
    dropped: Arc<AtomicU64>,
}

impl UsageSender {
    pub fn record(&self, usage: UsageRecord) -> bool {
        match self.sender.try_send(usage) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Closed(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

pub struct WriterSettings {
    pub capacity: usize,
    pub batch_size: usize,
    pub flush_interval: Duration,
}

pub fn spawn(
    pool: PgPool,
    budget: BudgetTracker,
    settings: WriterSettings,
) -> (UsageSender, JoinHandle<()>) {
    let (sender, receiver) = mpsc::channel(settings.capacity);
    let handle = tokio::spawn(run(pool, budget, receiver, settings));
    (
        UsageSender {
            sender,
            dropped: Arc::new(AtomicU64::new(0)),
        },
        handle,
    )
}

async fn run(
    pool: PgPool,
    budget: BudgetTracker,
    mut receiver: mpsc::Receiver<UsageRecord>,
    settings: WriterSettings,
) {
    let mut batch = Vec::with_capacity(settings.batch_size);
    let mut ticker = tokio::time::interval(settings.flush_interval);
    loop {
        tokio::select! {
            received = receiver.recv() => match received {
                Some(usage) => {
                    batch.push(usage);
                    if batch.len() >= settings.batch_size {
                        flush(&pool, &budget, &mut batch).await;
                    }
                }
                None => {
                    flush(&pool, &budget, &mut batch).await;
                    break;
                }
            },
            _ = ticker.tick() => flush(&pool, &budget, &mut batch).await,
        }
    }
}

async fn flush(pool: &PgPool, budget: &BudgetTracker, batch: &mut Vec<UsageRecord>) {
    if batch.is_empty() {
        return;
    }
    match retry(INSERT_ATTEMPTS, INSERT_BACKOFF, || {
        insert_batch(pool, batch)
    })
    .await
    {
        Ok(()) => {
            for usage in batch.iter() {
                if let Err(error) = budget.add(&usage.tenant_id, usage.cost_micro_usd).await {
                    tracing::warn!(%error, tenant_id = %usage.tenant_id, "budget counter update failed");
                }
            }
        }
        Err(error) => {
            tracing::error!(
                %error,
                rows = batch.len(),
                attempts = INSERT_ATTEMPTS,
                "usage batch insert failed after retries; batch dropped"
            );
        }
    }
    batch.clear();
}

async fn retry<T, E, F, Fut>(attempts: u32, backoff: Duration, mut operation: F) -> Result<T, E>
where
    E: Display,
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    let mut attempt = 1;
    loop {
        match operation().await {
            Ok(value) => return Ok(value),
            Err(error) if attempt < attempts => {
                tracing::warn!(%error, attempt, "usage batch insert failed; retrying");
                tokio::time::sleep(backoff * 2u32.pow(attempt - 1)).await;
                attempt += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

async fn insert_batch(pool: &PgPool, batch: &[UsageRecord]) -> Result<(), sqlx::Error> {
    let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
        "INSERT INTO usage_logs (tenant_id, model, prompt_tokens, completion_tokens, cost_micro_usd) ",
    );
    builder.push_values(batch, |mut row, usage| {
        row.push_bind(&usage.tenant_id)
            .push_bind(&usage.model)
            .push_bind(usage.prompt_tokens)
            .push_bind(usage.completion_tokens)
            .push_bind(usage.cost_micro_usd);
    });
    builder.build().execute(pool).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[tokio::test]
    async fn retry_returns_the_first_success() {
        let calls = Cell::new(0);

        let result: Result<&str, String> = retry(3, Duration::from_millis(1), || {
            calls.set(calls.get() + 1);
            let attempt = calls.get();
            async move {
                if attempt < 2 {
                    Err("transient".to_owned())
                } else {
                    Ok("written")
                }
            }
        })
        .await;

        assert_eq!(result, Ok("written"));
        assert_eq!(calls.get(), 2);
    }

    #[tokio::test]
    async fn retry_gives_up_after_the_last_attempt() {
        let calls = Cell::new(0);

        let result: Result<(), String> = retry(3, Duration::from_millis(1), || {
            calls.set(calls.get() + 1);
            async { Err("down".to_owned()) }
        })
        .await;

        assert_eq!(result, Err("down".to_owned()));
        assert_eq!(calls.get(), 3);
    }
}
