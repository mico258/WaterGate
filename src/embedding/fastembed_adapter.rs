use std::sync::Mutex;

use anyhow::{anyhow, Context};
use fastembed::{EmbeddingModel, TextEmbedding, TextInitOptions};

use super::Embedder;
use crate::config::ModelName;

impl From<ModelName> for EmbeddingModel {
    fn from(model: ModelName) -> Self {
        match model {
            ModelName::BgeSmallEnV15 => EmbeddingModel::BGESmallENV15,
            ModelName::NomicEmbedTextV15 => EmbeddingModel::NomicEmbedTextV15,
        }
    }
}

fn dimensions_for(model: ModelName) -> anyhow::Result<usize> {
    let model: EmbeddingModel = model.into();
    Ok(TextEmbedding::get_model_info(&model)?.dim)
}

pub struct FastEmbedAdapter {
    engine: Mutex<TextEmbedding>,
    dimensions: usize,
}

impl FastEmbedAdapter {
    pub fn new(model: ModelName, threads: usize) -> anyhow::Result<Self> {
        let dimensions = dimensions_for(model)?;
        let options = TextInitOptions::new(EmbeddingModel::from(model))
            .with_intra_threads(threads)
            .with_show_download_progress(false);
        let engine = TextEmbedding::try_new(options)?;
        Ok(Self {
            engine: Mutex::new(engine),
            dimensions,
        })
    }
}

impl Embedder for FastEmbedAdapter {
    fn dimensions(&self) -> usize {
        self.dimensions
    }

    fn embed(&self, text: &str) -> anyhow::Result<Vec<f32>> {
        let mut engine = self
            .engine
            .lock()
            .map_err(|_| anyhow!("embedding engine lock is poisoned"))?;
        let mut vectors = engine.embed([text], None)?;
        vectors.pop().context("embedding engine returned no vector")
    }
}
