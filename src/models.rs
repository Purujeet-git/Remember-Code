use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Playbook {
    pub id: Option<i64>,
    pub title: String,         // e.g., "Express JWT Auth with Refresh Tokens"
    pub stack: String,         // e.g., "node, express, typescript"
    pub summary: String,       // What gets embedded for semantic search
    pub template_code: String, // Clean, parameterized boilerplate
    pub gotchas: Vec<String>,  // Past bugs/fixes learned from previous runs
    pub usage_count: u32,      // Tracks your most-used patterns
}

#[derive(Debug, Clone)]
pub struct SearchMatch {
    pub playbook: Playbook,
    pub distance: f64, //Lower = closer semantic match
}
