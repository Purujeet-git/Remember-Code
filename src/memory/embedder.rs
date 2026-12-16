use std::path::PathBuf;

use anyhow::{Result, anyhow};
use fastembed::{EmbeddingModel, InitOptions, TextEmbedding, TextInitOptions};

pub struct Embedder {
    model: TextEmbedding,
}

impl Embedder {
    pub fn new() -> Result<Self> {
        Self::with_progress(true)
    }

  pub fn new_silent() -> Result<Self> {
        Self::with_progress(false)
    }

    fn with_progress(show_progress: bool) -> Result<Self> {
        let cache_dir = dirs::home_dir()
            .map(|h| h.join(".remember_code").join("fastembed_cache"))
            .unwrap_or_else(|| PathBuf::from(".fastembed_cache"));

        let _ = std::fs::create_dir_all(&cache_dir);

        let model = TextEmbedding::try_new(
            InitOptions::new(EmbeddingModel::AllMiniLML6V2) // match your existing model variant
                .with_cache_dir(cache_dir)
                .with_show_download_progress(show_progress),
        )?;
        Ok(Self { model })
    }
    
    pub fn embed_one(&mut self, text: &str) -> Result<Vec<f32>> {
        let mut embeddings = self.model.embed(vec![text], None)?;
        embeddings
            .pop()
            .ok_or_else(|| anyhow!("Failed to generate embedding"))
    }

    pub fn embed_batch(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        Ok(self.model.embed(texts.to_vec(), Some(32))?)
    }
}
