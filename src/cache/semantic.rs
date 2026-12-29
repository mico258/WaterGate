use std::time::{SystemTime, UNIX_EPOCH};

use qdrant_client::{
    qdrant::{
        Condition, CreateCollectionBuilder, Distance, Filter, PointStruct, QueryPointsBuilder,
        Range, UpsertPointsBuilder, VectorParamsBuilder,
    },
    Payload, Qdrant,
};
use serde_json::json;

use super::exact::Prompt;

pub const DEFAULT_TTL_SECONDS: u64 = 3600;

pub struct SemanticCache {
    client: Qdrant,
    collection: String,
    ttl_seconds: u64,
}

impl SemanticCache {
    pub fn new(url: &str, collection: impl Into<String>, ttl_seconds: u64) -> anyhow::Result<Self> {
        Ok(Self {
            client: Qdrant::from_url(url).build()?,
            collection: collection.into(),
            ttl_seconds,
        })
    }

    pub async fn ensure_collection(&self, dimensions: u64) -> anyhow::Result<()> {
        if self.client.collection_exists(&self.collection).await? {
            return Ok(());
        }
        let collection = CreateCollectionBuilder::new(&self.collection)
            .vectors_config(VectorParamsBuilder::new(dimensions, Distance::Cosine));
        self.client.create_collection(collection).await?;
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
