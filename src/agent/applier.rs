use anyhow::Result;
use std::fs::{self};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

pub struct FileChange {
    pub path: PathBuf,
    pub content: String,
}

/// Rejects absolute paths and `..` so the LLM can never write outside the current repo.
fn is_safe_relative_path(path: &Path) -> bool {
    if path.is_absolute() {
        return false;
    }
    !path.components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}

/// Extracts all `<file path="...">...</file>` blocks from the LLM response.
pub fn parse_file_changes(response: &str) -> Vec<FileChange> {
    let mut changes = Vec::new();
    let mut rest = response;

    while let Some(start_idx) = rest.find("<file ") {
        let after_file = &rest[start_idx + "<file ".len()..];
        let Some(tag_end) = after_file.find(">") else {
            break;
        };
        let attrs = &after_file[..tag_end];
        let after_open = &after_file[tag_end + 1..];
        let Some(close_idx) = after_open.find("</file>") else {
            break;
        };

        let raw_path = attrs
            .trim()
            .strip_prefix("path=")
            .map(|s| s.trim_matches(|c| c == '"' || c == '\''))
            .unwrap_or("");

        let content = after_open[..close_idx]
            .trim_start_matches("\r\n")
            .trim_start_matches('\n')
            .to_string();

        let path = PathBuf::from(raw_path);
        if !raw_path.is_empty() && is_safe_relative_path(&path) {
            changes.push(FileChange { path, content });
        }

        rest = &after_open[close_idx + "</file>".len()..];
        // let after_tag = &rest[start_idx + "<file path=\"".len()..];
        // let Some(quote_end) = after_tag.find("\">") else {
        //     break;
        // };

        // let raw_path = after_tag[..quote_end].trim();
        // let after_open = &after_tag[quote_end + 2..];

        // let Some(close_idx) = after_open.find("</file>") else {
        //     break;
        // };

        // let content = after_open[..close_idx]
        //     .trim_start_matches('\n')
        //     .trim_start_matches("\r\n")
        //     .to_string();

        // let path = PathBuf::from(raw_path);
        // if !raw_path.is_empty() && is_safe_relative_path(&path) {
        //     changes.push(FileChange { path, content });
        // } else {
        //     eprintln!("[Skipped unsafe path: {raw_path}]");
        // }

        // rest = &after_open[close_idx + "</file>".len()..];
    }

    if !changes.is_empty() {
        return changes;
    }

    let mut rest = response;
    while let Some(fence_start) = rest.find("```") {
        let after_fence = &rest[&fence_start + 3..];
        let Some(line_end) = after_fence.find('\n') else {
            break;
        };
        let body_start = &after_fence[line_end + 1..];
        let Some(fence_end) = body_start.find("```") else {
            break;
        };
        let block = &body_start[..fence_end];

        if let Some(first_nl) = block.find('\n') {
            let first_line = block[..first_nl].trim();
            let candidate = first_line
                .strip_prefix("//")
                .or_else(|| first_line.strip_prefix('#'))
                .map(str::trim)
                .unwrap_or("");

            if !candidate.is_empty() && candidate.contains('.') && !candidate.contains(' ') {
                let path = PathBuf::from(candidate);
                if is_safe_relative_path(&path) {
                    let content = block[first_nl + 1..].to_string();
                    changes.push(FileChange { path, content });
                }
            }
        }
        rest = &body_start[fence_end + 3..];
    }

    changes
}

/// Shows a preview of changes and writes them to disk if the user confirms.
pub fn prompt_and_apply(response: &str) -> Result<usize> {
    let changes = parse_file_changes(response);
    if changes.is_empty() {
        println!("\n [No <file> blocks detected in response - nothing written to disk]");
        return Ok(0);
    }

    println!("\nProposed file changes:");
    for change in &changes {
        let status = if change.path.exists() {
            "UPDATE"
        } else {
            "CREATE"
        };
        println!("  [{status}] {}", change.path.display());
    }

    print!("\nApply these changes to disk? [y/N]: ");
    io::stdout().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    if !matches!(input.trim().to_lowercase().as_str(), "y" | "yes") {
        println!("Skipped applying changes.");
        return Ok(0);
    }

    for change in &changes {
        if let Some(parent) = change.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        fs::write(&change.path, &change.content)?;
        println!("  Wrote {}", change.path.display());
    }

    Ok(changes.len())
}
