use crate::agent::llm::LlmClient;
use crate::models::Playbook;
use anyhow::{Result, anyhow};
use reqwest::Client;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue, USER_AGENT};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

const MAX_DIRECT_FILE_BYTES: u64 = 100_000;
const CHUNK_CHAR_LIMIT: usize = 1_200;
const CHUNK_OVERLAP_LINES: usize = 4;

#[derive(Debug, Clone)]
pub struct RepoCodePreview {
    pub repo: GithubRepo,
    pub file_paths: Vec<String>,
    pub estimated_chunks: usize,
    pub estimated_seconds: u64,
    pub rate_limit_remaining: Option<u32>,
    pub has_token: bool,
    pub warnings: Vec<String>,
}

pub const LARGE_REPO_FILE_THRESHOLD: usize = 250;

#[derive(Debug, Clone)]
pub struct RawIndexResult {
    pub playbooks: Vec<Playbook>,
    pub files_indexed: usize,
    pub files_skipped: usize,
    pub rate_limited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GithubRepo {
    pub name: String,
    pub full_name: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub default_branch: String,
    pub private: bool,
    pub stargazers_count: u32,
}

#[derive(Debug, Clone)]
pub struct RepoDigest {
    pub repo: GithubRepo,
    pub tree_paths: Vec<String>,
    pub files: Vec<(String, String)>,
}

#[derive(Debug, Deserialize)]
struct GitTreeResponse {
    tree: Vec<GitTreeItem>,
}

#[derive(Debug, Deserialize)]
struct GitTreeItem {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct DistilledPlaybookItem {
    title: String,
    stack: String,
    summary: String,
    template_code: String,
    #[serde(default)]
    gotchas: Vec<String>,
}

impl RepoCodePreview {
    pub fn is_large_repo(&self) -> bool {
        self.file_paths.len() > LARGE_REPO_FILE_THRESHOLD
    }
}

/// Parses "owner/repo", "https://github.com/owner/repo", or "repo" (using default_owner).
pub fn parse_repo_slug(input: &str, default_owner: Option<&str>) -> Result<(String, String)> {
    let cleaned = input.trim().trim_end_matches('/').trim_end_matches(".git");

    let path_part = if let Some(rest) = cleaned
        .strip_prefix("https://github.com/")
        .or_else(|| cleaned.strip_prefix("http://github.com/"))
        .or_else(|| cleaned.strip_prefix("github.com/"))
    {
        rest
    } else {
        cleaned
    };

    let parts: Vec<&str> = path_part.split('/').filter(|s| !s.is_empty()).collect();
    match parts.as_slice() {
        [owner, repo, ..] => Ok(((*owner).to_string(), (*repo).to_string())),
        [repo] => {
            let owner = default_owner
                .filter(|o| !o.trim().is_empty())
                .ok_or_else(|| {
                    anyhow!("Missing owner for '{repo}'. Use 'owner/repo' or set GITHUB_USERNAME.")
                })?;
            Ok((owner.trim().to_string(), (*repo).to_string()))
        }
        _ => Err(anyhow!("Invalid repository reference: '{input}'")),
    }
}

fn build_github_client(token: Option<&str>, raw_accept: bool) -> Result<Client> {
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static("remember-code"));
    if raw_accept {
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/vnd.github.raw+json"),
        );
    } else {
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/vnd.github+json"),
        );
    }

    if let Some(tok) = token.map(str::trim).filter(|t| !t.is_empty()) {
        let val = HeaderValue::from_str(&format!("Bearer {tok}"))
            .map_err(|_| anyhow!("Invalid GITHUB_TOKEN format"))?;
        headers.insert(AUTHORIZATION, val);
    }

    Ok(Client::builder().default_headers(headers).build()?)
}

/// Scans the repository tree in 1 API call and computes file/chunk counts, rate-limit status, and warnings.
pub async fn preview_repo_code(
    owner: &str,
    repo_name: &str,
    token: Option<&str>,
) -> Result<RepoCodePreview> {
    let json_client = build_github_client(token, false)?;
    let has_token = token.map(str::trim).filter(|t| !t.is_empty()).is_some();

    let repo_url = format!("https://api.github.com/repos/{owner}/{repo_name}");
    let repo_res = json_client.get(&repo_url).send().await?;
    let rate_limit_remaining = repo_res
        .headers()
        .get("x-ratelimit-remaining")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u32>().ok());

    if !repo_res.status().is_success() {
        let status = repo_res.status();
        let body = repo_res.text().await.unwrap_or_default();
        return Err(anyhow!(
            "Failed to fetch {owner}/{repo_name} ({status}):{body}"
        ));
    }

    let repo: GithubRepo = repo_res.json().await?;

    let tree_url = format!(
        "https://api.github.com/repos/{owner}/{repo_name}/git/trees/{}?recursive=1",
        repo.default_branch
    );
    let tree_res = json_client.get(&tree_url).send().await?;

    if tree_res.status().as_u16() == 409 {
        return Ok(RepoCodePreview {
            repo,
            file_paths: Vec::new(),
            estimated_chunks: 0,
            estimated_seconds: 0,
            rate_limit_remaining,
            has_token,
            warnings: vec!["Repository is empty (no commits yet).".to_string()],
        });
    }

    if !tree_res.status().is_success() {
        let status = tree_res.status();
        let body = tree_res.text().await.unwrap_or_default();
        return Err(anyhow!(
            "Failed to read file tree for {owner}/{repo_name} ({status}):{body}"
        ));
    }

    let tree_data: GitTreeResponse = tree_res.json().await?;
    let mut file_paths = Vec::new();
    let mut total_bytes: u64 = 0;
    let mut skipped_large = 0usize;

    for item in tree_data.tree {
        if item.kind != "blob"
            || should_ignore_path(&item.path)
            || !is_indexable_code_file(&item.path)
        {
            continue;
        }
        let size = item.size.unwrap_or(0);
        if size == 0 {
            continue;
        }
        if size > MAX_DIRECT_FILE_BYTES {
            skipped_large += 1;
            continue;
        }
        total_bytes += size;
        file_paths.push(item.path);
    }

    let estimated_chunks = ((total_bytes as usize) / CHUNK_CHAR_LIMIT).max(file_paths.len());

    // ~150ms per file network + ~40ms per chunk local ONNX embedding
    let estimated_seconds = ((file_paths.len() as u64) / 6) + ((estimated_chunks as u64) / 20) + 2;

    let mut warnings = Vec::new();
    warnings.push(format!(
        "Direct-to-vector will fetch {} source files (~{} vector chunks) and may take ~{}s",
        file_paths.len(),
        estimated_chunks,
        estimated_seconds
    ));

    if skipped_large > 0 {
        warnings.push(format!(
            "{skipped_large} large/generated files (>100KB) will be skipped automatically."
        ));
    }

    if let Some(rem) = rate_limit_remaining
        && (rem as usize) < file_paths.len() + 2
    {
        if has_token {
            warnings.push(format!(
                    "Github API rate limit is low ({rem} requests left, need {}). Partial results will be saved if throttled.",
                    file_paths.len()
                ));
        } else {
            warnings.push(format!(
                    "Unauthenticated Github limit has only {rem} requests remaining (need {}). Add a GITHUB_TOKEN via `remember-code config` for 5000 req/hr.",
                    file_paths.len()
                ));
        }
    }

    if file_paths.len() > 250 {
        warnings.push(
            "Large repository (>250 source files): this will noticeably increase ~/.remember-code/memory.db size."
            .to_string(),
        );
    }

    Ok(RepoCodePreview {
        repo,
        file_paths,
        estimated_chunks,
        estimated_seconds,
        rate_limit_remaining,
        has_token,
        warnings,
    })
}

/// Fetches all eligible source files concurrently (8 at a time) and splits them into vector-ready Playbook chunks.
pub async fn fetch_all_repo_playbooks(
    preview: &RepoCodePreview,
    token: Option<&str>,
) -> Result<RawIndexResult> {
    if preview.file_paths.is_empty() {
        return Ok(RawIndexResult {
            playbooks: Vec::new(),
            files_indexed: 0,
            files_skipped: 0,
            rate_limited: false,
        });
    }

    let raw_client = build_github_client(token, true)?;
    let full_name = preview.repo.full_name.clone();
    let repo_lang = preview
        .repo
        .language
        .clone()
        .unwrap_or_else(|| "code".to_string())
        .to_lowercase();

    let semaphore = Arc::new(Semaphore::new(8));
    let mut join_set: JoinSet<(String, std::result::Result<String, bool>)> = JoinSet::new();

    for path in preview.file_paths.iter().cloned() {
        let client = raw_client.clone();
        let repo_slug = full_name.clone();
        let permit_pool = Arc::clone(&semaphore);

        join_set.spawn(async move {
            let Ok(_permit) = permit_pool.acquire_owned().await else {
                return (path, Err(false));
            };

            let url = format!("https://api.github.com/repos/{repo_slug}/contents/{path}");
            match client.get(&url).send().await {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    if status == 403 || status == 429 {
                        return (path, Err(true)); // rate limited
                    }
                    if !resp.status().is_success() {
                        return (path, Err(false));
                    }
                    match resp.text().await {
                        Ok(text) => (path, Ok(text)),
                        Err(_) => (path, Err(false)),
                    }
                }
                Err(_) => (path, Err(false)),
            }
        });
    }

    let mut playbooks = Vec::new();
    let mut files_indexed = 0usize;
    let mut files_skipped = 0usize;
    let mut rate_limited = false;

    while let Some(joined) = join_set.join_next().await {
        let Ok((path, outcome)) = joined else {
            files_skipped += 1;
            continue;
        };

        match outcome {
            Ok(content) => {
                // Skip minified single-line files (e.g. bundled JS/CSS)
                if is_likely_minified(&content) {
                    files_skipped += 1;
                    continue;
                }

                let file_ext = path.rsplit('.').next().unwrap_or("txt").to_lowercase();
                let stack = format!("{repo_lang}, {file_ext}, repo:{full_name}");
                let chunks = chunk_code_by_lines(&content, CHUNK_CHAR_LIMIT, CHUNK_OVERLAP_LINES);
                let total_parts = chunks.len();

                for (idx, chunk) in chunks.into_iter().enumerate() {
                    let part_label = if total_parts > 1 {
                        format!(" (part {}/{})", idx + 1, total_parts)
                    } else {
                        String::new()
                    };

                    playbooks.push(Playbook {
                        id: None,
                        title: format!("[Code] {full_name}: {path}{part_label}"),
                        stack: stack.clone(),
                        summary: format!(
                            "Source file `{path}` from reference repository `{full_name}`{part_label}."
                        ),
                        template_code: chunk,
                        gotchas: Vec::new(),
                        usage_count: 1,
                    });
                }
                files_indexed += 1;
            }
            Err(was_rate_limit) => {
                if was_rate_limit {
                    rate_limited = true;
                }
                files_skipped += 1;
            }
        }
    }

    Ok(RawIndexResult {
        playbooks,
        files_indexed,
        files_skipped,
        rate_limited,
    })
}
fn is_indexable_code_file(path: &str) -> bool {
    let lower = path.to_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);

    if lower.ends_with(".min.js") || lower.ends_with(".min.css") || lower.ends_with(".map") {
        return false;
    }

    if matches!(
        file_name,
        "dockerfile" | "makefile" | "cargo.toml" | "package.json" | "pyproject.toml" | "go.mod"
    ) || file_name.starts_with("readme")
    {
        return true;
    }

    let allowed_exts = [
        ".rs", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".py", ".go", ".java", ".kt", ".cpp",
        ".cc", ".c", ".h", ".hpp", ".cs", ".rb", ".php", ".swift", ".sql", ".sh", ".ps1", ".yml",
        ".yaml", ".toml", ".graphql", ".proto", ".md",
    ];
    allowed_exts.iter().any(|ext| lower.ends_with(ext))
}

fn is_likely_minified(content: &str) -> bool {
    let lines: Vec<&str> = content.lines().take(5).collect();
    lines.iter().any(|line| line.len() > 1_000)
}

fn chunk_code_by_lines(content: &str, max_chars: usize, overlap_lines: usize) -> Vec<String> {
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }

    let mut chunks = Vec::new();
    let mut start = 0;

    while start < lines.len() {
        let mut end = start;
        let mut char_count = 0;

        while end < lines.len() {
            let line_len = lines[end].len() + 1;
            if char_count + line_len > max_chars && end > start {
                break;
            }
            char_count += line_len;
            end += 1;
        }

        chunks.push(lines[start..end].join("\n"));
        if end >= lines.len() {
            break;
        }
        start = end.saturating_sub(overlap_lines).max(start + 1);
    }

    chunks
}

/// Lists repositories for a GitHub user (or the authenticated token owner if username is None).
pub async fn list_repos(username: Option<&str>, token: Option<&str>) -> Result<Vec<GithubRepo>> {
    let client = build_github_client(token, false)?;
    let clean_user = username.map(str::trim).filter(|u| !u.is_empty());
    let has_token = token.map(str::trim).filter(|t| !t.is_empty()).is_some();

    let url = match (clean_user, has_token) {
        (None, true) => {
            "https://api.github.com/user/repos?sort=updated&per_page=30&affiliation=owner"
                .to_string()
        }
        (Some(u), _) => {
            format!("https://api.github.com/users/{u}/repos?sort=updated&per_page=30&type=owner")
        }
        (None, false) => {
            return Err(anyhow!(
                "Provide a GitHub username or set GITHUB_TOKEN to list repositories."
            ));
        }
    };

    let res = client.get(&url).send().await?;
    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        return Err(anyhow!("GitHub API error ({status}): {body}"));
    }

    let repos: Vec<GithubRepo> = res.json().await?;
    Ok(repos)
}

/// Fetches repository metadata, file tree, README, manifests, and core source files.
pub async fn fetch_repo_digest(
    owner: &str,
    repo_name: &str,
    token: Option<&str>,
) -> Result<RepoDigest> {
    let json_client = build_github_client(token, false)?;
    let raw_client = build_github_client(token, true)?;

    let repo_url = format!("https://api.github.com/repos/{owner}/{repo_name}");
    let repo_res = json_client.get(&repo_url).send().await?;
    if !repo_res.status().is_success() {
        let status = repo_res.status();
        let body = repo_res.text().await.unwrap_or_default();
        return Err(anyhow!(
            "Failed to fetch {owner}/{repo_name} ({status}): {body}"
        ));
    }
    let repo: GithubRepo = repo_res.json().await?;

    let tree_url = format!(
        "https://api.github.com/repos/{owner}/{repo_name}/git/trees/{}?recursive=1",
        repo.default_branch
    );
    let tree_res = json_client.get(&tree_url).send().await?;
    let mut tree_paths = Vec::new();
    let mut candidate_files: Vec<(u8, String)> = Vec::new();

    if tree_res.status().is_success()
        && let Ok(tree_data) = tree_res.json::<GitTreeResponse>().await
    {
        for item in tree_data.tree {
            if item.kind != "blob" {
                continue;
            }
            if should_ignore_path(&item.path) {
                continue;
            }
            tree_paths.push(item.path.clone());

            if item.size.unwrap_or(0) <= 28_000
                && let Some(priority) = file_priority(&item.path)
            {
                candidate_files.push((priority, item.path));
            }
        }
    }

    candidate_files.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.len().cmp(&b.1.len())));
    candidate_files.truncate(8);

    let mut files = Vec::new();
    for (_, path) in candidate_files {
        let content_url =
            format!("https://api.github.com/repos/{owner}/{repo_name}/contents/{path}");
        if let Ok(resp) = raw_client.get(&content_url).send().await
            && resp.status().is_success()
            && let Ok(text) = resp.text().await
        {
            let clipped: String = text.chars().take(7_000).collect();
            files.push((path, clipped));
        }
    }

    tree_paths.truncate(80);
    Ok(RepoDigest {
        repo,
        tree_paths,
        files,
    })
}

impl RepoDigest {
    pub fn format_for_prompt(&self) -> String {
        let mut out = format!(
            "Repository: {}\nDescription: {}\nPrimary Language: {}\n\nDirectory Tree (sample):\n{}\n\nKey Files:\n",
            self.repo.full_name,
            self.repo.description.as_deref().unwrap_or("None"),
            self.repo.language.as_deref().unwrap_or("Unknown"),
            self.tree_paths.join("\n")
        );

        for (path, content) in &self.files {
            out.push_str(&format!("\n--- FILE: {path} ---\n{content}\n"));
        }
        out
    }
}

/// Uses the configured LLM to extract 1-3 focused, reusable coding playbooks from a reference repo.
pub async fn distill_repo_playbooks(llm: &LlmClient, digest: &RepoDigest) -> Result<Vec<Playbook>> {
    let system_prompt = r#"You are a principal software architect extracting reusable engineering Playbooks from a developer's reference GitHub repository.
Analyze the repository structure, dependencies, and source files, and extract 1 to 3 distinct, high-value reusable Playbooks (e.g., core stack/architecture blueprint, key integration/pipeline pattern, or setup gotchas).

Return ONLY a valid JSON array with no markdown fences or extra commentary, matching this exact schema:
[
  {
    "title": "Descriptive pattern title (include project/domain context)",
    "stack": "comma, separated, technologies",
    "summary": "1-2 sentences describing what problem this pattern solves and when to reuse it (embedded for vector search)",
    "template_code": "Compact, parameterized architectural skeleton (max 35 lines). Show core structure/signatures—never dump full files.",
    "gotchas": ["Important architectural rule, edge case, or config pitfall"]
  }
]"#;

    let user_prompt = format!(
        "Extract reusable reference playbooks from this GitHub repository:\n\n{}",
        digest.format_for_prompt()
    );

    let raw = llm.chat(system_prompt, &user_prompt).await?;

    let start = raw
        .find('[')
        .ok_or_else(|| anyhow!("LLM did not return a JSON array:\n{raw}"))?;
    let end = raw
        .rfind(']')
        .ok_or_else(|| anyhow!("LLM response missing closing ']':\n{raw}"))?;

    let items: Vec<DistilledPlaybookItem> = serde_json::from_str(&raw[start..=end])
        .map_err(|e| anyhow!("Failed to parse distilled repo playbooks: {e}\nRaw:\n{raw}"))?;

    Ok(items
        .into_iter()
        .map(|item| Playbook {
            id: None,
            title: item.title,
            stack: item.stack,
            summary: item.summary,
            template_code: item.template_code,
            gotchas: item.gotchas,
            usage_count: 1,
        })
        .collect())
}

fn should_ignore_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    let ignored_dirs = [
        "node_modules/",
        "target/",
        ".git/",
        ".next/",
        "dist/",
        "build/",
        "__pycache__/",
        ".venv/",
        "venv/",
        "vendor/",
    ];
    if ignored_dirs
        .iter()
        .any(|d| lower.starts_with(d) || lower.contains(&format!("/{d}")))
    {
        return true;
    }

    let ignored_exts = [
        ".lock", ".png", ".jpg", ".jpeg", ".gif", ".webp", ".ico", ".svg", ".woff", ".woff2",
        ".ttf", ".pdf", ".zip", ".exe", ".dll", ".so", ".dylib", ".db", ".sqlite", ".onnx",
    ];
    ignored_exts.iter().any(|ext| lower.ends_with(ext))
}

fn file_priority(path: &str) -> Option<u8> {
    let lower = path.to_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);

    if file_name.starts_with("readme") {
        return Some(1);
    }
    if matches!(
        file_name,
        "cargo.toml"
            | "package.json"
            | "pyproject.toml"
            | "requirements.txt"
            | "go.mod"
            | "dockerfile"
            | "docker-compose.yml"
            | "docker-compose.yaml"
    ) {
        return Some(2);
    }

    let code_exts = [
        ".rs", ".ts", ".tsx", ".js", ".jsx", ".py", ".go", ".java", ".cpp", ".c",
    ];
    if code_exts.iter().any(|ext| lower.ends_with(ext)) {
        let depth = path.matches('/').count();
        if depth <= 3 {
            return Some(3 + depth as u8);
        }
    }

    None
}
