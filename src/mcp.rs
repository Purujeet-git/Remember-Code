use crate::memory::MemoryEngine;
use crate::models::Playbook;
use anyhow::{Result, anyhow};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const HIT_THRESHOLD: f64 = 1.15;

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
struct ForgetArgs {
    id: i64,
}

pub async fn run() -> Result<()> {
    let db_path = crate::config::db_path()?;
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
    db_path: &PathBuf,
    f: F,
) -> Result<T>
where
    F: FnOnce(&mut MemoryEngine) -> Result<T> + Send + 'static,
    T: Send + 'static,
{
    let state = Arc::clone(state);
    let db_path = db_path.clone();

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
    db_path: &PathBuf,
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

            match with_engine(state, db_path, move |engine| {
                engine.recall(&parsed.query, top_k)
            })
            .await
            {
                Ok(matches) if matches.is_empty() => {
                    tool_ok("No playbooks found in memory yet.")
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
            match with_engine(state, db_path, |engine| engine.list()).await {
                Ok(list) if list.is_empty() => tool_ok("No playbooks saved yet."),
                Ok(list) => {
                    let mut out = String::new();
                    for pb in list {
                        out.push_str(&format!(
                            "- [#{}] **{}** ({}) — used {}x: {}\n",
                            pb.id.unwrap_or(0),
                            pb.title,
                            pb.stack,
                            pb.usage_count,
                            pb.summary
                        ));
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