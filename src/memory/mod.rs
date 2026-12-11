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

    pub fn save_playbooks_batch(&mut self,playbooks:&[Playbook]) -> Result<usize> {
        if playbooks.is_empty() {
            return Ok(0);   
        }

        let index_texts: Vec<String> = playbooks
            .iter()
            .map(|pb| {
                format!(
                    "{} | Stack: {} | {}\n{}",
                    pb.title,pb.stack, pb.summary,pb.template_code
                )
            })
            .collect();

        let embeddings = self.embedder.embed_batch(&index_texts)?;
        let pairs: Vec<(Playbook,Vec<f32>)> = playbooks
            .iter()
            .cloned()
            .zip(embeddings.into_iter())
            .collect();
        
        self.store.insert_playbooks_batch(&pairs)
    }

    pub fn forget_by_prefix(&mut self, prefix: &str) -> Result<usize> {
        self.store.delete_by_title_prefix(prefix)
    }

    pub fn recall(&mut self, query:&str, top_k:usize) -> Result<Vec<SearchMatch>> {
        let query_vec = self.embedder.embed_one(query)?;
        self.store.search(&query_vec, top_k)
    }

    pub fn list(&self) -> Result<Vec<Playbook>> {
        self.store.list_playbook()
    }

    pub fn list_curated(&self) -> Result<Vec<Playbook>> {
        self.store.list_curated_playbooks()
    }

    pub fn list_indexed_repos(&self) -> Result<Vec<(String,usize)>> {
        self.store.list_indexed_repos()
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