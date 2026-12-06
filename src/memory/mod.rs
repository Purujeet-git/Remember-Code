pub mod embedder;
pub mod store;

use crate::models::{Playbook,SearchMatch};
use anyhow::Result;
use embedder::Embedder;
use std::path::Path;
use store::VectorStore;

pub struct MemoryEngine {
    embedder: Embedder,
    store:VectorStore,
}

impl MemoryEngine {
    pub fn open<P: AsRef<Path>>(db_path:P) -> Result<Self> {
        let embedder = Embedder::new()?;
        let store = VectorStore::open(db_path)?;
        Ok(Self {embedder,store})
    }

    pub fn open_silent<P: AsRef<Path>>(db_path:P) -> Result<Self> {
        let embedder = Embedder::new_silent()?;
        let store = VectorStore::open(db_path)?;
        Ok(Self { embedder, store })
    }

    pub fn save_playbook(&mut self,playbook:&Playbook) -> Result<i64> {
        let index_text = format!(
            "{} | Stack:{} | {}",
            playbook.title, playbook.stack,playbook.summary
        );

        let embedding = self.embedder.embed_one(&index_text)?;
        self.store.insert_playbook(playbook,&embedding)
    }

    pub fn recall(&mut self, query:&str, top_k:usize) -> Result<Vec<SearchMatch>> {
        let query_vec = self.embedder.embed_one(query)?;
        self.store.search(&query_vec, top_k)
    }

    pub fn list(&self) -> Result<Vec<Playbook>> {
        self.store.list_playbook()
    }

    pub fn forget(&mut self,id:i64) -> Result<()> {
        self.store.delete_playbook(id)
    }

    pub fn get(&self,id:i64) -> Result<Option<Playbook>> {
        self.store.get_playbook(id)
    }

    pub fn update_playbook(&mut self, id:i64, playbook: &Playbook) -> Result<()> {
        let index_text = format!(
            "{} | Stack: {} | {}",
            playbook.title, playbook.stack,playbook.summary
        );

        let embedding = self.embedder.embed_one(&index_text)?;
        self.store.update_playbook(id, playbook, &embedding)
    }
}   