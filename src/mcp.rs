use crate::memory::{HIT_THRESHOLD, MemoryEngine};
use crate::models::Playbook;
use anyhow::{Result, anyhow};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Debug, Deserialize)]
struct ForgetRepoArgs {
    repo: String,
}

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: String,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Deserialize)]
struct RecallArgs {
    query: String,
    top_k: Option<usize>,
    /// Optional repository filter (e.g. "owner/repo" or "repo") to restrict recall to one codebase
    repo: Option<String>,
    /// Optional comma-seperated stack/tag filter (e.g. "rust","python","fastapi","nextjs")
    stack: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SavePlaybookArgs {
    title: String,
    stack: String,
    summary: String,
    template_code: String,
    #[serde(default)]
    gotchas: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct UpdatePlaybookArgs {
    id: i64,
    title: String,
    stack: String,
    summary: String,
    template_code: String,
    #[serde(default)]
    gotchas: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct IndexGithubRepoCodeArgs {
    repo: String,
    #[serde(default)]
    confirm: bool,
    ///Optional cap:Automatically skip repo if source files exceed this number  (e.g. 250)
    #[serde(default)]
    max_files: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct ForgetArgs {
    id: i64,
}

#[derive(Debug, Deserialize)]
struct SaveGithubConfigArgs {
    username: String,
    token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ListGithubReposArgs {
    username: Option<String>,
}

#[derive(Debug, Deserialize)]
struct InspectGithubRepoArgs {
    /// Repository slug like "owner/repo", repo name (if GITHUB_USERNAME is set), or GitHub URL
    repo: String,
}

pub async fn run() -> Result<()> {
    let db_path = crate::config::db_path()?;
    crate::config::load_env();
    let state: Arc<Mutex<Option<MemoryEngine>>> = Arc::new(Mutex::new(None));

    let stdin = BufReader::new(tokio::io::stdin());
    let mut lines = stdin.lines();
    let mut stdout = tokio::io::stdout();

    eprintln!(
        "[remember-code] MCP stdio server started (db: {})",
        db_path.display()
    );

    while let Some(raw_line) = lines.next_line().await? {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let req: JsonRpcRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let err_resp = jsonrpc_error(Value::Null, -32700, format!("Parse error: {e}"));
                write_json_line(&mut stdout, &err_resp).await?;
                continue;
            }
        };

        // Notifications have no `id` and must not receive a response
        let Some(id) = req.id else {
            continue;
        };

        let response = match req.method.as_str() {
            "initialize" => {
                let protocol_version = req
                    .params
                    .get("protocolVersion")
                    .and_then(|v| v.as_str())
                    .unwrap_or("2024-11-05");

                jsonrpc_ok(
                    id,
                    json!({
                        "protocolVersion": protocol_version,
                        "capabilities": {
                            "tools": {}
                        },
                        "serverInfo": {
                            "name": "remember-code",
                            "version": env!("CARGO_PKG_VERSION")
                        }
                    }),
                )
            }
            "ping" => jsonrpc_ok(id, json!({})),
            "tools/list" => jsonrpc_ok(id, json!({ "tools": tool_definitions() })),
            "tools/call" => {
                let result = handle_tool_call(&state, &db_path, req.params).await;
                jsonrpc_ok(id, result)
            }
            other => jsonrpc_error(id, -32601, format!("Method not found: {other}")),
        };

        write_json_line(&mut stdout, &response).await?;
    }

    Ok(())
}

async fn with_engine<F, T>(
    state: &Arc<Mutex<Option<MemoryEngine>>>,
    db_path: &Path,
    f: F,
) -> Result<T>
where
    F: FnOnce(&mut MemoryEngine) -> Result<T> + Send + 'static,
    T: Send + 'static,
{
    let state = Arc::clone(state);
    let db_path = db_path.to_path_buf();

    tokio::task::spawn_blocking(move || {
        let mut guard = state
            .lock()
            .map_err(|_| anyhow!("Memory engine mutex poisoned"))?;
        if guard.is_none() {
            eprintln!("[remember-code] Initializing fastembed + sqlite-vec...");
            *guard = Some(MemoryEngine::open_silent(&db_path)?);
        }
        let engine = guard.as_mut().expect("engine initialized");
        f(engine)
    })
    .await
    .map_err(|e| anyhow!("Background worker panicked: {e}"))?
}

async fn handle_tool_call(
    state: &Arc<Mutex<Option<MemoryEngine>>>,
    db_path: &Path,
    params: Value,
) -> Value {
    let tool_name = params
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    match tool_name {
        "recall_playbooks" => {
            let parsed: RecallArgs = match serde_json::from_value(args) {
                Ok(a) => a,
                Err(e) => return tool_error(format!("Invalid arguments: {e}")),
            };
            let top_k = parsed.top_k.unwrap_or(3).clamp(1, 10);
            let filter = crate::memory::RecallFilter {
                repo: parsed.repo.clone(),
                stack: parsed.stack.clone(),
            };
            let filter_for_closure = filter.clone();

            // let repo_filter = parsed
            //     .repo
            //     .as_deref()
            //     .map(str::trim)
            //     .filter(|s| !s.is_empty())
            //     .map(|s| s.to_lowercase());

            // let fetch_k = if repo_filter.is_some() {
            //     (top_k * 10).min(80)
            // }else{
            //     top_k
            // };

            match with_engine(state, db_path, move |engine| {
                let mut matches =
                    engine.recall_filtered(&parsed.query, top_k, &filter_for_closure)?;

                let hit_ids: Vec<i64> = matches
                    .iter()
                    .filter(|m| m.distance < crate::memory::HIT_THRESHOLD)
                    .filter_map(|m| m.playbook.id)
                    .collect();

                if !hit_ids.is_empty() {
                    engine.increment_usage(&hit_ids)?;
                    for m in &mut matches {
                        if m.distance < crate::memory::HIT_THRESHOLD {
                            m.playbook.usage_count += 1;
                        }
                    }
                }

                Ok(matches)
            })
            .await
            {
                Ok(matches) if matches.is_empty() => {
                    if filter.is_empty() {
                        tool_ok("No matching playbooks found.")
                    } else {
                        tool_ok(format!(
                            "No matching playbooks found for filters (repo: {}, stack: {}). Try broadening or removing filters.",
                            filter.repo.as_deref().unwrap_or("any"),
                            filter.stack.as_deref().unwrap_or("any"),
                        ))
                    }
                }
                Ok(matches) => {
                    let mut out = String::new();
                    for m in matches {
                        let pb = m.playbook;
                        let badge = if m.distance < HIT_THRESHOLD {
                            "STRONG HIT"
                        } else {
                            "WEAK MATCH"
                        };
                        out.push_str(&format!(
                            "### Playbook #{} — {} [{badge} | distance: {:.4} | used {}x]\n\
                             **Stack:** {}\n\
                             **Summary:** {}\n\n\
                             **Template Code:**\n```\n{}\n```\n",
                            pb.id.unwrap_or(0),
                            pb.title,
                            m.distance,
                            pb.usage_count,
                            pb.stack,
                            pb.summary,
                            pb.template_code
                        ));
                        if !pb.gotchas.is_empty() {
                            out.push_str("**Known Gotchas:**\n");
                            for g in pb.gotchas {
                                out.push_str(&format!("- {g}\n"));
                            }
                        }
                        out.push_str("\n---\n\n");
                    }
                    tool_ok(out)
                }
                Err(e) => tool_error(format!("Recall failed: {e}")),
            }
        }

        "save_playbook" => {
            let parsed: SavePlaybookArgs = match serde_json::from_value(args) {
                Ok(a) => a,
                Err(e) => return tool_error(format!("Invalid arguments: {e}")),
            };
            let pb = Playbook {
                id: None,
                title: parsed.title,
                stack: parsed.stack,
                summary: parsed.summary,
                template_code: parsed.template_code,
                gotchas: parsed.gotchas,
                usage_count: 1,
            };
            let title = pb.title.clone();

            match with_engine(state, db_path, move |engine| engine.save_playbook(&pb)).await {
                Ok(id) => tool_ok(format!("Saved Playbook #{id}: \"{title}\"")),
                Err(e) => tool_error(format!("Failed to save playbook: {e}")),
            }
        }

        "index_github_repo_code" => {
            crate::config::load_env();
            let parsed: IndexGithubRepoCodeArgs = match serde_json::from_value(args) {
                Ok(a) => a,
                Err(e) => return tool_error(format!("Invalid arguments: {e}")),
            };

            let env_user = std::env::var("GITHUB_USERNAME").ok();
            let env_token = std::env::var("GITHUB_TOKEN").ok();

            let (owner, repo_name) =
                match crate::github::parse_repo_slug(&parsed.repo, env_user.as_deref()) {
                    Ok(pair) => pair,
                    Err(e) => return tool_error(e.to_string()),
                };

            let preview =
                match crate::github::preview_repo_code(&owner, &repo_name, env_token.as_deref())
                    .await
                {
                    Ok(p) => p,
                    Err(e) => return tool_error(format!("Failed to scan repo: {e}")),
                };

            if preview.file_paths.is_empty() {
                return tool_ok(format!(
                    "No indexable source files found in {owner}/{repo_name}. Warnings {:?}",
                    preview.warnings
                ));
            }

            if let Some(limit) = parsed.max_files
                && preview.file_paths.len() > limit
            {
                return tool_ok(format!(
                    "SKIPPED `{}`: repository has {} source files, which exceeds max_files ({limit}).",
                    preview.repo.full_name,
                    preview.file_paths.len()
                ));
            }

            if !parsed.confirm {
                let mut msg = format!(
                    "WARNING: Full-codebase vector indexing for `{}` will take time.\n\
                     - Source files to fetch: {}\n\
                     - Estimated vector chunks: ~{}\n\
                     - Estimated duration: ~{} seconds\n\n\
                     Warnings & Scenarios:\n",
                    preview.repo.full_name,
                    preview.file_paths.len(),
                    preview.estimated_chunks,
                    preview.estimated_seconds
                );

                for w in &preview.warnings {
                    msg.push_str(&format!("- {w}\n"));
                }
                msg.push_str(
                    "\nAsk the user to confirm they want to proceed despite the time required, then call `index_github_repo_code` again with `confirm:true`.",
                );
                return tool_ok(msg);
            }

            let repo_slug = preview.repo.full_name.clone();
            let result =
                match crate::github::fetch_all_repo_playbooks(&preview, env_token.as_deref()).await
                {
                    Ok(r) => r,
                    Err(e) => return tool_error(format!("Failed fetching files: {e}")),
                };

            let prefix = format!("[Code] {repo_slug}:");
            let playbooks = result.playbooks;
            let files_indexed = result.files_indexed;
            let files_skipped = result.files_skipped;
            let rate_limited = result.rate_limited;

            match with_engine(state, db_path, move |engine| {
                let removed = engine.forget_by_prefix(&prefix)?;
                let saved = engine.save_playbooks_batch(&playbooks)?;
                Ok((removed, saved))
            })
            .await
            {
                Ok((removed, saved)) => {
                    let rl_note = if rate_limited {
                        " (stopped early due to Github API rate limit: partial progress saved)"
                    } else {
                        ""
                    };
                    tool_ok(format!(
                        "Indexed {saved} code vectors across {files_indexed} files from `{repo_slug}` (replaced {removed} old chunks,skipped {files_skipped}){rl_note}. "
                    ))
                }
                Err(e) => tool_error(format!("Failed saving code vectors: {e}")),
            }
        }

        "update_playbook" => {
            let parsed: UpdatePlaybookArgs = match serde_json::from_value(args) {
                Ok(a) => a,
                Err(e) => return tool_error(format!("Invalid arguments: {e}")),
            };
            let id = parsed.id;
            let pb = Playbook {
                id: Some(id),
                title: parsed.title,
                stack: parsed.stack,
                summary: parsed.summary,
                template_code: parsed.template_code,
                gotchas: parsed.gotchas,
                usage_count: 1, // SQL increments existing usage_count automatically
            };
            let title = pb.title.clone();

            match with_engine(state, db_path, move |engine| {
                if engine.get(id)?.is_none() {
                    return Err(anyhow!("Playbook #{id} does not exist"));
                }
                engine.update_playbook(id, &pb)
            })
            .await
            {
                Ok(()) => tool_ok(format!("Updated Playbook #{id}: \"{title}\"")),
                Err(e) => tool_error(format!("Failed to update playbook: {e}")),
            }
        }

        "list_playbooks" => {
            match with_engine(state, db_path, |engine| {
                let curated = engine.list_curated()?;
                let repos = engine.list_indexed_repos()?;
                Ok((curated, repos))
            })
            .await
            {
                Ok((curated, repos)) if curated.is_empty() && repos.is_empty() => {
                    tool_ok("No playbooks or indexed repositories saved yet.")
                }
                Ok((curated, repos)) => {
                    let mut out = String::new();

                    if !curated.is_empty() {
                        out.push_str("### Curated Playbooks\n");
                        for pb in curated {
                            out.push_str(&format!(
                                "- [#{}] **{}** ({}) — used {}x: {}\n",
                                pb.id.unwrap_or(0),
                                pb.title,
                                pb.stack,
                                pb.usage_count,
                                pb.summary
                            ));
                        }
                        out.push('\n');
                    }

                    if !repos.is_empty() {
                        let total_chunks: usize = repos.iter().map(|(_, c)| *c).sum();
                        out.push_str(&format!(
                            "### Indexed GitHub Repositories ({} repos, {} code vectors)\n",
                            repos.len(),
                            total_chunks
                        ));
                        for (repo, count) in repos {
                            out.push_str(&format!("- **{repo}** — {count} chunks\n"));
                        }
                    }

                    tool_ok(out)
                }
                Err(e) => tool_error(format!("Failed to list playbooks: {e}")),
            }
        }
        "forget_playbook" => {
            let parsed: ForgetArgs = match serde_json::from_value(args) {
                Ok(a) => a,
                Err(e) => return tool_error(format!("Invalid arguments: {e}")),
            };
            let id = parsed.id;

            match with_engine(state, db_path, move |engine| engine.forget(id)).await {
                Ok(()) => tool_ok(format!("Deleted Playbook #{id}")),
                Err(e) => tool_error(format!("Failed to delete playbook: {e}")),
            }
        }

        "forget_github_repo" => {
            crate::config::load_env();
            let parsed: ForgetRepoArgs = match serde_json::from_value(args) {
                Ok(a) => a,
                Err(e) => return tool_error(format!("Invalid arguments: {e}")),
            };

            let env_user = std::env::var("GITHUB_USERNAME").ok();
            let (owner, repo_name) =
                match crate::github::parse_repo_slug(&parsed.repo, env_user.as_deref()) {
                    Ok(pair) => pair,
                    Err(e) => return tool_error(e.to_string()),
                };

            let slug = format!("{owner}/{repo_name}");
            let prefix = format!("[Code] {slug}:");

            match with_engine(state, db_path, move |engine| {
                engine.forget_by_prefix(&prefix)
            })
            .await
            {
                Ok(0) => tool_ok(format!("No indexed code chunks found for `{slug}`.")),
                Ok(removed) => tool_ok(format!(
                    "Removed {removed} indexed code chunks for `{slug}`."
                )),
                Err(e) => tool_error(format!("Failed to remove repo chunks: {e}")),
            }
        }

        "save_github_config" => {
            let parsed: SaveGithubConfigArgs = match serde_json::from_value(args) {
                Ok(a) => a,
                Err(e) => return tool_error(format!("Invalid arguments : {e}")),
            };

            let token_str = parsed.token.as_deref().unwrap_or("");
            match crate::config::upsert_env_vars(&[
                ("GITHUB_USERNAME", parsed.username.trim()),
                ("GITHUB_TOKEN", token_str),
            ]) {
                Ok(_) => tool_ok(format!(
                    "Saved Github username '{}' to ~/.remember_code/.env.",
                    parsed.username.trim()
                )),
                Err(e) => tool_error(format!("Failed to save Github config : {e}")),
            }
        }

        "list_github_repos" => {
            crate::config::load_env();
            let parsed: ListGithubReposArgs =
                serde_json::from_value(args).unwrap_or(ListGithubReposArgs { username: None });
            let env_user = std::env::var("GITHUB_USERNAME").ok();
            let env_token = std::env::var("GITHUB_TOKEN").ok();
            let target_user = parsed.username.or(env_user);

            match crate::github::list_repos(target_user.as_deref(), env_token.as_deref()).await {
                Ok(repos) if repos.is_empty() => {
                    tool_ok("No repositories found for that Github Account.")
                }

                Ok(repos) => {
                    let mut out = String::from(
                        "Available Github Repositories (ask the user which ones they want to use as reference playbooks):\n\n",
                    );
                    for (idx, r) in repos.iter().enumerate() {
                        let lang = r.language.as_deref().unwrap_or("Unknown");
                        let desc = r.description.as_deref().unwrap_or("No description");
                        let vis = if r.private { "private" } else { "public" };
                        out.push_str(&format!(
                            "{}. **{}** (`{}`| {}) - {}\n",
                            idx + 1,
                            r.full_name,
                            lang,
                            vis,
                            desc
                        ));
                    }
                    tool_ok(out)
                }
                Err(e) => tool_error(format!(
                    "Could not list Github repos: {e}. Ask the user for their Github username (and optional Personal Access Token) and call `save_github_config` first."
                )),
            }
        }

        "inspect_github_repo" => {
            crate::config::load_env();
            let parsed: InspectGithubRepoArgs = match serde_json::from_value(args) {
                Ok(a) => a,
                Err(e) => return tool_error(format!("Invalid arguments: {e}")),
            };
            let env_user = std::env::var("GITHUB_USERNAME").ok();
            let env_token = std::env::var("GITHUB_TOKEN").ok();

            let (owner, repo_name) =
                match crate::github::parse_repo_slug(&parsed.repo, env_user.as_deref()) {
                    Ok(pair) => pair,
                    Err(e) => return tool_error(e.to_string()),
                };

            match crate::github::fetch_repo_digest(&owner, &repo_name, env_token.as_deref()).await {
                Ok(digest) => {
                    let mut out = digest.format_for_prompt();
                    out.push_str(
                        "\n\nINSTRUCTION: Extract 1 to 3 focused, reusable, architectural/pattern playbooks from this reference repository and call `save_playbook` for each one so they are indexed in vector memory.",
                    );
                    tool_ok(out)
                }
                Err(e) => tool_error(format!("Failed to inspect Github repo: {e}")),
            }
        }

        other => tool_error(format!("Unknown tool: {other}")),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "recall_playbooks",
            "description": "Search the user's procedural coding memory (sqlite-vec) for proven boilerplate templates, architectural patterns, and past bug gotchas before writing code or debugging.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Natural-language description of the feature, stack, or error to match against saved playbooks."
                    },
                    "top_k": {
                        "type": "integer",
                        "description": "Number of closest playbooks to return (1-10, default 3)."
                    },
                    "repo": {
                        "type": "string",
                        "description": "Optional repository name or 'owner/repo' filter to scope recall strictly to a specific company or reference codebase."
                    },
                    "stack":{
                        "type":"string",
                        "description":"Optional comma-seperated stack or tag filter (e.g. 'rust','python,fastapi','nextjs') to scope semantic recall."
                    }
                },
                "required": ["query"]
            }
        },
        {
            "name": "save_playbook",
            "description": "Save a newly solved reusable coding pattern or bug fix into procedural memory. Keep template_code concise (architectural skeleton, under ~40 lines).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Short descriptive title" },
                    "stack": { "type": "string", "description": "Comma-separated technologies (e.g. 'rust, tokio, sqlite')" },
                    "summary": { "type": "string", "description": "1-2 sentences describing what problem this solves (embedded for vector search)" },
                    "template_code": { "type": "string", "description": "Compact reusable code skeleton or core pattern" },
                    "gotchas": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Key pitfalls, edge cases, or fixes learned"
                    }
                },
                "required": ["title", "stack", "summary", "template_code"]
            }
        },
        {
            "name": "update_playbook",
            "description": "Evolve an existing playbook by ID—merging new gotchas, improving the template, and incrementing its usage count.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "description": "Existing playbook ID to update" },
                    "title": { "type": "string" },
                    "stack": { "type": "string" },
                    "summary": { "type": "string" },
                    "template_code": { "type": "string" },
                    "gotchas": {
                        "type": "array",
                        "items": { "type": "string" }
                    }
                },
                "required": ["id", "title", "stack", "summary", "template_code"]
            }
        },
        {
            "name": "list_playbooks",
            "description": "List all saved playbooks ordered by usage count (compact index without full template code).",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "forget_playbook",
            "description": "Delete an outdated or unwanted playbook by its numeric ID.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "description": "Playbook ID to delete" }
                },
                "required": ["id"]
            }
        },
        {
            "name":"forget_github_repo",
            "description":"Remove all raw-code vector chunks indexed from a specific Github repository.",
            "inputSchema": {
                "type":"object",
                "properties":{
                    "repo":{
                        "type":"string",
                        "description":"Repository in 'owner/repo' format or repo name if GITHUB_USERNAME is set"
                    }
                },
                "required":["repo"]
            }
        },
        {
            "name": "save_github_config",
            "description": "Save the user's GitHub username and optional Personal Access Token so remember-code can list and import reference repositories.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "username": {
                        "type": "string",
                        "description": "GitHub username (e.g. 'Purujeet-git')"
                    },
                    "token": {
                        "type": "string",
                        "description": "Optional GitHub Personal Access Token (required only for private repositories)"
                    }
                },
                "required": ["username"]
            }
        },
        {
            "name": "list_github_repos",
            "description": "List the user's GitHub repositories so they can choose which products/projects to use as references for development.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "username": {
                        "type": "string",
                        "description": "Optional GitHub username override (defaults to saved GITHUB_USERNAME)"
                    }
                }
            }
        },
        {
            "name": "index_github_repo_code",
            "description": "Index ALL source code files of a GitHub repository directly into sqlite-vec as searchable code chunks (no LLM distillation). Always call with confirm=false first to preview file counts/warnings and warn the user that it will take time.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "repo": {
                        "type": "string",
                        "description": "Repository in 'owner/repo' format or repo name if GITHUB_USERNAME is set"
                    },
                    "confirm": {
                        "type": "boolean",
                        "description": "Set to false (default) to scan and warn the user about time/rate-limits; set to true only after user confirms."
                    },
                    "max_files":{
                        "type":"integer",
                        "description":"Optionally safety cap: skip indexing if the repository has more source files than this number (e.g. 250)."
                    }
                },
                "required": ["repo"]
            }
        },
        {
            "name": "inspect_github_repo",
            "description": "Fetch a GitHub repository's directory tree, README, dependency manifests, and key source files so reusable patterns can be saved via save_playbook.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "repo": {
                        "type": "string",
                        "description": "Repository in 'owner/repo' format, full GitHub URL, or repo name if GITHUB_USERNAME is configured"
                    }
                },
                "required": ["repo"]
            }
        }
    ])
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i64, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn tool_ok(text: impl Into<String>) -> Value {
    json!({
        "content": [{ "type": "text", "text": text.into() }],
        "isError": false
    })
}

fn tool_error(text: impl Into<String>) -> Value {
    json!({
        "content": [{ "type": "text", "text": text.into() }],
        "isError": true
    })
}

async fn write_json_line(stdout: &mut tokio::io::Stdout, payload: &Value) -> Result<()> {
    let mut serialized = serde_json::to_string(payload)?;
    serialized.push('\n');
    stdout.write_all(serialized.as_bytes()).await?;
    stdout.flush().await?;
    Ok(())
}
