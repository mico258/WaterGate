pub mod fastembed_adapter;

pub use fastembed_adapter::FastEmbedAdapter;

pub trait Embedder: Send + Sync {
    fn dimensions(&self) -> usize;

    fn embed(&self, text: &str) -> anyhow::Result<Vec<f32>>;
}
