use anyhow::Result;
use std::fs;
use std::path::Path;

const MAX_DEPTH: usize = 3;
const MAX_TREE_ENTRIES: usize = 80;
const MAX_MANIFEST_CHARS: usize = 2_500;
const MAX_MANIFEST: usize = 4;

const IGNORED_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "__pycache__",
    "venv",
    "vendor",
    "coverage",
    "out",
];

const MANIFEST_FILES: &[&str] = &[
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "requirements.txt",
    "go.mod",
    "tsconfig.json",
    "Dockerfile",
    "docker-compose.yml",
    "docker-compose.yaml",
];

#[derive(Debug, Clone, Default)]
pub struct ProjectContext {
    pub root_name: String,
    pub detected_stack: Vec<String>,
    pub manifests: Vec<(String, String)>,
    pub tree: Vec<String>,
}

impl ProjectContext {
    pub fn is_empty(&self) -> bool {
        self.manifests.is_empty() && self.tree.is_empty()
    }

    pub fn summary_line(&self) -> String {
        let stack = if self.detected_stack.is_empty() {
            "unknown stack".to_string()
        } else {
            self.detected_stack.join(", ")
        };
        let manifest_names: Vec<&str> = self.manifests.iter().map(|(k, _)| k.as_str()).collect();
        let manifests_str = if manifest_names.is_empty() {
            "no manifests".to_string()
        } else {
            manifest_names.join(", ")
        };
        format!(
            "{} | stack: {} | {} paths | manifests: {}",
            self.root_name,
            stack,
            self.tree.len(),
            manifests_str
        )
    }

    pub fn format_for_prompt(&self) -> String {
        if self.is_empty() {
            return String::new();
        }

        let mut out = format!("LOCAL PROJECT CONTEXT ({}):\n", self.root_name);

        if !self.detected_stack.is_empty() {
            out.push_str(&format!(
                "Detected Stack: {}\n",
                self.detected_stack.join(", ")
            ));
        }

        if !self.tree.is_empty() {
            out.push_str("\nDirectory Tree:\n");
            for path in &self.tree {
                out.push_str(&format!("    {path}\n"));
            }
        }

        for (name, content) in &self.manifests {
            out.push_str(&format!("\n--- MANIFEST: {name} ---\n{content}\n"));
        }

        out
    }
}

pub fn scan_current_dir() -> Result<ProjectContext> {
    let cwd = std::env::current_dir()?;
    scan_directory(&cwd)
}

pub fn scan_directory(root: &Path) -> Result<ProjectContext> {
    if is_unsafe_scan_root(root) {
        return Ok(ProjectContext::default());
    }

    let root_name = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace")
        .to_string();

    let mut manifests = Vec::new();
    let mut stack = Vec::new();

    for &manifest_name in MANIFEST_FILES {
        if manifests.len() >= MAX_MANIFEST {
            break;
        }

        let path = root.join(manifest_name);
        if path.is_file()
            && let Ok(content) = fs::read_to_string(&path)
        {
            detect_stack_from_manifest(manifest_name, &content, &mut stack);
            let clipped: String = content.chars().take(MAX_MANIFEST_CHARS).collect();
            manifests.push((manifest_name.to_string(), clipped));
        }
    }

    let mut tree = Vec::new();
    walk_dir(root, root, 0, &mut tree);

    //ONly keep project context if this looks like an actual project directory

    if manifests.is_empty() && tree.is_empty() {
        return Ok(ProjectContext::default());
    }

    Ok(ProjectContext {
        root_name,
        detected_stack: stack,
        manifests,
        tree,
    })
}

fn is_unsafe_scan_root(root: &Path) -> bool {
    if root.parent().is_none() {
        return true;
    }
    if let Some(home) = dirs::home_dir()
        && root == home
    {
        return true;
    }
    false
}

fn walk_dir(base: &Path, current: &Path, depth: usize, out: &mut Vec<String>) {
    if depth > MAX_DEPTH || out.len() >= MAX_TREE_ENTRIES {
        return;
    }

    let Ok(read_dir) = fs::read_dir(current) else {
        return;
    };

    let mut entries: Vec<_> = read_dir.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        if out.len() >= MAX_TREE_ENTRIES {
            break;
        }

        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_lowercase();

        //Skip dotfiles/dotdirs (.git, .env, .next, .venv, etc.)
        if lower.starts_with('.') {
            continue;
        }

        let path = entry.path();
        if path.is_dir() {
            if IGNORED_DIRS.contains(&lower.as_str()) {
                continue;
            }

            if let Ok(rel) = path.strip_prefix(base) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                out.push(format!("{rel_str}/"));
            }
            walk_dir(base, &path, depth + 1, out);
        } else if path.is_file() {
            if is_ignored_file(&lower) {
                continue;
            }
            if let Ok(rel) = path.strip_prefix(base) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
}

fn is_ignored_file(lower_name: &str) -> bool {
    let ignored_exts = [
        ".lock", ".png", ".jpg", ".jpeg", ".gif", ".webp", ".ico", ".woff", ".woff2", ".ttf",
        ".pdf", ".zip", ".exe", ".dll", ".so", ".dylib", ".db", ".sqlite", ".onnx", ".map",
    ];

    lower_name == "package-lock.json"
        || lower_name == "yarn.lock"
        || lower_name == "pnpm-lock.yaml"
        || ignored_exts.iter().any(|ext| lower_name.ends_with(ext))
}

fn push_unique(stack: &mut Vec<String>, tag: &str) {
    if !stack.iter().any(|t| t == tag) {
        stack.push(tag.to_string());
    }
}

fn detect_stack_from_manifest(name: &str, content: &str, stack: &mut Vec<String>) {
    let lower = content.to_lowercase();
    match name {
        "Cargo.toml" => {
            push_unique(stack, "rust");
            if lower.contains("tokio") {
                push_unique(stack, "tokio");
            }
            if lower.contains("axum") {
                push_unique(stack, "axum");
            }
            if lower.contains("actix") {
                push_unique(stack, "actix");
            }
        }
        "package.json" => {
            push_unique(stack, "javascript");
            if lower.contains("\"typescript\"") {
                push_unique(stack, "typescript");
            }
            if lower.contains("\"next\"") {
                push_unique(stack, "nextjs");
            }
            if lower.contains("\"react\"") {
                push_unique(stack, "react");
            }
            if lower.contains("\"express\"") {
                push_unique(stack, "express");
            }
            if lower.contains("\"tailwindcss\"") {
                push_unique(stack, "tailwind");
            }
        }

        "tsconfig.json" => push_unique(stack, "typescript"),
        "pyproject.toml" | "requirements.txt" => {
            push_unique(stack, "python");
            if lower.contains("fastapi") {
                push_unique(stack, "fastapi");
            }
            if lower.contains("django") {
                push_unique(stack, "django");
            }
            if lower.contains("langchain") || lower.contains("langgraph") {
                push_unique(stack, "langchain");
            }
        }

        "go.mod" => push_unique(stack, "go"),
        "Dockerfile" | "docker-compose.yml" | "docker-compose.yaml" => {
            push_unique(stack, "docker");
        }
        _ => {}
    }
}
