use crate::memory::{MemoryEngine, matches_stack_filter};
use crate::models::Playbook;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub const PACK_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybookPack {
    pub version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub playbooks: Vec<PortablePlaybook>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortablePlaybook {
    pub title: String,
    pub stack: String,
    pub summary: String,
    pub template_code: String,
    #[serde(default)]
    pub gotchas: Vec<String>,
}

impl From<&Playbook> for PortablePlaybook {
    fn from(pb: &Playbook) -> Self {
        Self {
            title: pb.title.clone(),
            stack: pb.stack.clone(),
            summary: pb.summary.clone(),
            template_code: pb.template_code.clone(),
            gotchas: pb.gotchas.clone(),
        }
    }
}

#[derive(Debug, Default)]
pub struct ImportStats {
    pub added: usize,
    pub updated: usize,
    pub skipped: usize,
}

pub fn export_pack(
    engine: &MemoryEngine,
    out_path: &Path,
    stack_filter: Option<&str>,
    description: Option<String>,
) -> Result<usize> {
    let mut curated = engine.list_curated()?;

    if let Some(sf) = stack_filter.map(str::trim).filter(|s| !s.is_empty()) {
        curated.retain(|pb| matches_stack_filter(&pb.stack, sf));
    }

    let playbooks: Vec<PortablePlaybook> = curated.iter().map(PortablePlaybook::from).collect();
    let count = playbooks.len();

    let pack = PlaybookPack {
        version: PACK_VERSION,
        description: description
            .map(|d| d.trim().to_string())
            .filter(|d| !d.is_empty()),
        playbooks,
    };

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let json = serde_json::to_string_pretty(&pack)?;
    fs::write(out_path, json)
        .with_context(|| format!("Failed to write playbook pack to {}", out_path.display()))?;

    Ok(count)
}

pub fn import_pack(
    engine: &mut MemoryEngine,
    in_path: &Path,
    overwrite: bool,
) -> Result<ImportStats> {
    let raw = fs::read_to_string(in_path)
        .with_context(|| format!("Failed to read playbook pack from {}", in_path.display()))?;
    let pack: PlaybookPack = serde_json::from_str(&raw)
        .with_context(|| format!("Invalid playbook pack JSON in {}", in_path.display()))?;

    if pack.version != PACK_VERSION {
        bail!(
            "Unsupported playbook pack version {} (expected {})",
            pack.version,
            PACK_VERSION
        );
    }

    let existing = engine.list_curated()?;
    let mut existing_by_title: HashMap<String, Playbook> = existing
        .into_iter()
        .map(|pb| (pb.title.trim().to_lowercase(), pb))
        .collect();

    let mut stats = ImportStats::default();
    let mut to_insert = Vec::new();

    for item in pack.playbooks {
        let key = item.title.trim().to_lowercase();
        if key.is_empty() {
            stats.skipped += 1;
            continue;
        }

        if let Some(existing_pb) = existing_by_title.get(&key) {
            if overwrite {
                if let Some(id) = existing_pb.id {
                    let updated = Playbook {
                        id: Some(id),
                        title: item.title,
                        stack: item.stack,
                        summary: item.summary,
                        template_code: item.template_code,
                        gotchas: item.gotchas,
                        usage_count: existing_pb.usage_count,
                    };
                    engine.update_playbook_preserving_usage(id, &updated)?;
                    stats.updated += 1;
                } else {
                    stats.skipped += 1;
                }
            } else {
                stats.skipped += 1;
            }
        } else {
            let new_pb = Playbook {
                id: None,
                title: item.title,
                stack: item.stack,
                summary: item.summary,
                template_code: item.template_code,
                gotchas: item.gotchas,
                usage_count: 1,
            };
            existing_by_title.insert(key, new_pb.clone());
            to_insert.push(new_pb);
        }
    }

    if !to_insert.is_empty() {
        stats.added = engine.save_playbooks_batch(&to_insert)?;
    }

    Ok(stats)
}
