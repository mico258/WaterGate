use watergate::{
    config::ModelName,
    embedding::{Embedder, FastEmbedAdapter},
};

#[test]
fn bge_small_embeds_text_with_its_declared_dimensions() {
    let embedder = FastEmbedAdapter::new(ModelName::BgeSmallEnV15, 2)
        .expect("model downloads on first run and loads from the cache afterwards");

    let vector = embedder
        .embed("How do I reset my password?")
        .expect("embedding succeeds");

    assert_eq!(embedder.dimensions(), 384);
    assert_eq!(vector.len(), embedder.dimensions());
    assert!(vector.iter().all(|value| value.is_finite()));
}

#[test]
fn same_text_produces_the_same_vector() {
    let embedder = FastEmbedAdapter::new(ModelName::BgeSmallEnV15, 2)
        .expect("model downloads on first run and loads from the cache afterwards");

    let first = embedder.embed("refund policy").expect("embedding succeeds");
    let second = embedder.embed("refund policy").expect("embedding succeeds");

    assert_eq!(first, second);
}
