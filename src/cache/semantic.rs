use std::time::{Duration, SystemTime, UNIX_EPOCH};

use qdrant_client::{
    qdrant::{
        vectors_config, CollectionStatus, Condition, CreateCollectionBuilder,
        CreateFieldIndexCollectionBuilder, Distance, FieldType, Filter, PointStruct,
        QueryPointsBuilder, Range, UpsertPointsBuilder, VectorParamsBuilder,
    },
    Payload, Qdrant,
};
use serde_json::json;

use super::exact::Prompt;

pub const DEFAULT_TTL_SECONDS: u64 = 3600;
const QDRANT_REQUEST_TIMEOUT: Duration = Duration::from_millis(100);
const QDRANT_CONNECT_TIMEOUT: Duration = Duration::from_millis(100);
const QDRANT_SETUP_TIMEOUT: Duration = Duration::from_secs(5);
const READY_POLL_ATTEMPTS: usize = 50;
const READY_POLL_INTERVAL: Duration = Duration::from_millis(100);
const INDEXED_KEYWORD_FIELDS: [&str; 3] = ["tenant_id", "model", "options_hash"];

pub struct SemanticCache {
    client: Qdrant,
    setup_client: Qdrant,
    collection: String,
    ttl_seconds: u64,
}

impl SemanticCache {
    pub fn new(url: &str, collection: impl Into<String>, ttl_seconds: u64) -> anyhow::Result<Self> {
        let client = Qdrant::from_url(url)
            .timeout(QDRANT_REQUEST_TIMEOUT)
            .connect_timeout(QDRANT_CONNECT_TIMEOUT)
            .skip_compatibility_check()
            .build()?;
        let setup_client = Qdrant::from_url(url)
            .timeout(QDRANT_SETUP_TIMEOUT)
            .connect_timeout(QDRANT_CONNECT_TIMEOUT)
            .skip_compatibility_check()
            .build()?;
        Ok(Self {
            client,
            setup_client,
            collection: collection.into(),
            ttl_seconds,
        })
    }

    pub async fn ensure_collection(&self, dimensions: u64) -> anyhow::Result<()> {
        if !self.collection_exists().await? {
            let collection = CreateCollectionBuilder::new(&self.collection)
                .vectors_config(VectorParamsBuilder::new(dimensions, Distance::Cosine));
            match self.setup_client.create_collection(collection).await {
                Ok(_) => {}
                Err(error) if self.collection_exists().await? => {
                    tracing::debug!(%error, "collection was created concurrently");
                }
                Err(error) => return Err(error.into()),
            }
        }
        self.wait_until_ready().await?;
        self.check_dimensions(dimensions).await?;
        self.create_payload_indexes().await
    }

    async fn check_dimensions(&self, dimensions: u64) -> anyhow::Result<()> {
        let info = self
            .setup_client
            .collection_info(self.collection.clone())
            .await?;
        let existing = info
            .result
            .and_then(|result| result.config)
            .and_then(|config| config.params)
            .and_then(|params| params.vectors_config)
            .and_then(|vectors| vectors.config);
        match existing {
            Some(vectors_config::Config::Params(params)) if params.size == dimensions => Ok(()),
            _ => anyhow::bail!(
                "collection {} does not store {dimensions}-dimensional vectors; use a new collection name or re-create it",
                self.collection
            ),
        }
    }

    async fn collection_exists(&self) -> anyhow::Result<bool> {
        Ok(self
            .setup_client
            .collection_exists(&self.collection)
            .await?)
    }

    async fn wait_until_ready(&self) -> anyhow::Result<()> {
        for _ in 0..READY_POLL_ATTEMPTS {
            let info = self
                .setup_client
                .collection_info(self.collection.clone())
                .await?;
            if info
                .result
                .is_some_and(|result| result.status == CollectionStatus::Green as i32)
            {
                return Ok(());
            }
            tokio::time::sleep(READY_POLL_INTERVAL).await;
        }
        anyhow::bail!("collection {} did not become ready", self.collection)
    }

    async fn create_payload_indexes(&self) -> anyhow::Result<()> {
        for field in INDEXED_KEYWORD_FIELDS {
            let index =
                CreateFieldIndexCollectionBuilder::new(&self.collection, field, FieldType::Keyword);
            self.setup_client.create_field_index(index).await?;
        }
        Ok(())
    }

    pub async fn insert(
        &self,
        prompt: &Prompt<'_>,
        vector: Vec<f32>,
        response: &str,
    ) -> anyhow::Result<()> {
        let payload = Payload::try_from(json!({
            "tenant_id": prompt.tenant_id,
            "model": prompt.model,
            "temperature": prompt.temperature,
            "options_hash": prompt.options_hash(),
            "response": response,
            "expires_at": unix_now() + self.ttl_seconds,
        }))?;
        let point = PointStruct::new(prompt.point_id(), vector, payload);
        let upsert = UpsertPointsBuilder::new(&self.collection, vec![point]).wait(true);
        self.client.upsert_points(upsert).await?;
        Ok(())
    }

    pub async fn search(
        &self,
        prompt: &Prompt<'_>,
        vector: Vec<f32>,
        min_score: f32,
    ) -> anyhow::Result<Option<String>> {
        let filter = Filter::all([
            Condition::matches("tenant_id", prompt.tenant_id.to_string()),
            Condition::matches("model", prompt.model.to_string()),
            Condition::matches("options_hash", prompt.options_hash()),
            Condition::range(
                "temperature",
                Range {
                    gte: Some(prompt.temperature),
                    lte: Some(prompt.temperature),
                    ..Default::default()
                },
            ),
            Condition::range(
                "expires_at",
                Range {
                    gt: Some(unix_now() as f64),
                    ..Default::default()
                },
            ),
        ]);
        let query = QueryPointsBuilder::new(&self.collection)
            .query(vector)
            .filter(filter)
            .limit(1)
            .score_threshold(min_score)
            .with_payload(true);
        let response = self.client.query(query).await?;
        Ok(response
            .result
            .into_iter()
            .next()
            .and_then(|point| point.payload.get("response")?.as_str().cloned()))
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after the Unix epoch")
        .as_secs()
}
