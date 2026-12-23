pub mod embedder;
pub mod store;

use crate::models::{Playbook, SearchMatch};
use anyhow::Result;
use embedder::Embedder;
use std::{path::Path};
use store::VectorStore;

pub const HIT_THRESHOLD: f64 = 1.15;

pub struct MemoryEngine {
    embedder: Embedder,
    store: VectorStore,
}

#[derive(Debug, Clone, Default)]
pub struct RecallFilter {
    pub repo: Option<String>,
    pub stack: Option<String>,
}

impl RecallFilter {
    pub fn is_empty(&self) -> bool {
        self.repo
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_none()
            && self
                .stack
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_none()
    }
}

impl MemoryEngine {
    pub fn open<P: AsRef<Path>>(db_path: P) -> Result<Self> {
        let embedder = Embedder::new()?;
        let store = VectorStore::open(db_path)?;
        Ok(Self { embedder, store })
    }

    pub fn open_silent<P: AsRef<Path>>(db_path: P) -> Result<Self> {
        let embedder = Embedder::new_silent()?;
        let store = VectorStore::open(db_path)?;
        Ok(Self { embedder, store })
    }

    pub fn save_playbook(&mut self, playbook: &Playbook) -> Result<i64> {
        let index_text = build_index_text(playbook);
        let embedding = self.embedder.embed_one(&index_text)?;
        self.store.insert_playbook(playbook, &embedding)
    }

    pub fn save_playbooks_batch(&mut self, playbooks: &[Playbook]) -> Result<usize> {
        if playbooks.is_empty() {
            return Ok(0);
        }

        let index_texts: Vec<String> = playbooks.iter().map(build_index_text).collect();

        let embeddings = self.embedder.embed_batch(&index_texts)?;
        let pairs: Vec<(Playbook, Vec<f32>)> = playbooks.iter().cloned().zip(embeddings).collect();

        self.store.insert_playbooks_batch(&pairs)
    }

    pub fn forget_by_prefix(&mut self, prefix: &str) -> Result<usize> {
        self.store.delete_by_title_prefix(prefix)
    }

    pub fn recall(&mut self, query: &str, top_k: usize) -> Result<Vec<SearchMatch>> {
        let query_vec = self.embedder.embed_one(query)?;
        self.store.search(&query_vec, top_k)
    }

    pub fn recall_filtered(
        &mut self,
        query: &str,
        top_k: usize,
        filter: &RecallFilter,
    ) -> Result<Vec<SearchMatch>> {
        let repo_filter = filter
            .repo
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase);

        let stack_tags: Vec<String> = filter
            .stack
            .as_deref()
            .unwrap_or("")
            .split(',')
            .map(normalize_tag)
            .filter(|s| !s.is_empty())
            .collect();

        let fetch_k = if repo_filter.is_some() || !stack_tags.is_empty() {
            (top_k * 25).clamp(100, 400)
        } else {
            top_k
        };

        let mut matches = self.recall(query, fetch_k)?;

        if let Some(ref rf) = repo_filter {
            matches.retain(|m| {
                m.playbook.title.to_lowercase().contains(rf)
                    || m.playbook.stack.to_lowercase().contains(rf)
            });
        }

        if !stack_tags.is_empty() {
            matches.retain(|m| matches_all_stack_tags(&m.playbook.stack, &stack_tags));
        }

        matches.truncate(top_k);
        Ok(matches)
    }

    pub fn list(&self) -> Result<Vec<Playbook>> {
        self.store.list_playbook()
    }

    pub fn list_curated(&self) -> Result<Vec<Playbook>> {
        self.store.list_curated_playbooks()
    }

    pub fn list_indexed_repos(&self) -> Result<Vec<(String, usize)>> {
        self.store.list_indexed_repos()
    }

    pub fn forget(&mut self, id: i64) -> Result<()> {
        self.store.delete_playbook(id)
    }

    pub fn increment_usage(&mut self, ids: &[i64]) -> Result<()> {
        self.store.increment_usage(ids)
    }

    pub fn get(&self, id: i64) -> Result<Option<Playbook>> {
        self.store.get_playbook(id)
    }

    pub fn update_playbook(&mut self, id: i64, playbook: &Playbook) -> Result<()> {
        let index_text = build_index_text(playbook);

        let embedding = self.embedder.embed_one(&index_text)?;
        self.store.update_playbook(id, playbook, &embedding, true)
    }

    pub fn update_playbook_preserving_usage(&mut self, id: i64, playbook: &Playbook) -> Result<()> {
        let index_text = build_index_text(playbook);
        let embedding = self.embedder.embed_one(&index_text)?;
        self.store.update_playbook(id, playbook, &embedding, false)
    }
}

pub fn matches_stack_filter(playbook_stack: &str, stack_filter: &str) -> bool {
    let required: Vec<String> = stack_filter
        .split(',')
        .map(normalize_tag)
        .filter(|s| !s.is_empty())
        .collect();

    if required.is_empty() {
        return true;
    }
    matches_all_stack_tags(playbook_stack, &required)
}

fn normalize_tag(raw: &str) -> String {
    raw.trim().to_lowercase().replace(['.', '-', ' '], "")
}

fn tag_aliases(tag: &str) -> &'static [&'static str] {
    match tag {
        "rs" | "rust" => &["rs", "rust"],
        "ts" | "tsx" | "typescript" => &["ts", "tsx", "typescript"],
        "js" | "jsx" | "javascript" => &["js", "jsx", "javascript"],
        "py" | "python" => &["py", "python"],
        "cpp" | "cc" | "c++" => &["cpp", "cc", "c++"],
        "sh" | "bash" | "shell" => &["sh", "bash", "shell"],
        "yml" | "yaml" => &["yml", "yaml"],
        "md" | "markdown" => &["md", "markdown"],
        "node" | "nodejs" => &["node", "nodejs"],
        "next" | "nextjs" => &["next", "nextjs"],
        "react" | "reactjs" => &["react", "reactjs"],
        _ => &[],
    }
}

fn matches_all_stack_tags(playbook_stack: &str, required_tags: &[String]) -> bool {
    let entry_tags: Vec<String> = playbook_stack
        .split(',')
        .map(normalize_tag)
        .filter(|s| !s.is_empty())
        .collect();

    required_tags.iter().all(|req| {
        let aliases = tag_aliases(req.as_str());
        entry_tags.iter().any(|entry| {
            if aliases.is_empty() {
                entry == req || (req.len() >= 4 && entry.contains(req.as_str()))
            } else {
                aliases
                    .iter()
                    .any(|a| entry == a || (a.len() >= 4 && entry.contains(a)))
            }
        })
    })
}

fn build_index_text(pb: &Playbook) -> String {
    if pb.title.starts_with("[Code] ") {
        format!(
            "{} | Stack: {} | {}\n{}",
            pb.title, pb.stack, pb.summary, pb.template_code
        )
    } else {
        format!("{} | Stack: {} | {}", pb.title, pb.stack, pb.summary)
    }
}
