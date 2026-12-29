use qdrant_client::{
    qdrant::{
        Condition, CreateCollectionBuilder, Distance, Filter, PointStruct, QueryPointsBuilder,
        Range, UpsertPointsBuilder, VectorParamsBuilder,
    },
    Payload, Qdrant,
};
use serde_json::json;

use super::exact::Prompt;

pub struct SemanticCache {
    client: Qdrant,
    collection: String,
}

impl SemanticCache {
    pub fn new(url: &str, collection: impl Into<String>) -> anyhow::Result<Self> {
        Ok(Self {
            client: Qdrant::from_url(url).build()?,
            collection: collection.into(),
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
