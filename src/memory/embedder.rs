use anyhow::{anyhow,Result};
use fastembed::{EmbeddingModel, TextEmbedding, TextInitOptions};

pub struct Embedder {
    model: TextEmbedding,
}

impl Embedder {
    pub fn new() -> Result<Self> {
        let model = TextEmbedding::try_new(
            TextInitOptions::new(EmbeddingModel::AllMiniLML6V2)
                .with_show_download_progress(true),
        )?;
        Ok(Self { model })
    }

    pub fn embed_one(&mut self, text:&str) -> Result<Vec<f32>> {
        let mut embeddings = self.model.embed(vec![text],None)?;
        embeddings
            .pop()
            .ok_or_else(|| anyhow!("Failed to generate embedding"))
    }
}