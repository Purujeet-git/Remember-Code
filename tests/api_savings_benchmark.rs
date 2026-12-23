use remember_code::memory::{HIT_THRESHOLD, MemoryEngine, RecallFilter};
use remember_code::models::Playbook;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

struct BenchmarkScenario {
    name: &'static str,
    query: &'static str,
    stack_filter: &'static str,
    relevant_files: &'static [&'static str],
    /// Conservative agentic discovery turns memory (e.g. list/grep + read files + answer)
    baseline_agent_turns: usize,
    playbook: Playbook,
}

fn unique_temp_db(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("remember_code_{prefix}_{nanos}.db"))
}

fn estimate_tokens(text: &str) -> usize {
    // Standard ~4 chars/token heuristic for English + code
    text.chars().count().div_ceil(4)
}

fn format_playbook_payload(pb: &Playbook) -> String {
    format!(
        "Playbook: {}\nStack: {}\nSummary: {}\nTemplate:\n{}\nGotchas:\n-{}",
        pb.title,
        pb.stack,
        pb.summary,
        pb.template_code,
        pb.gotchas.join("\n- ")
    )
}

fn collect_all_src_bytes(dir: &Path) -> usize {
    let mut total = 0;
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };

    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.is_dir() {
            total += collect_all_src_bytes(&path);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs")
            && let Ok(content) = fs::read_to_string(&path)
        {
            total += content.chars().count();
        }
    }

    total
}

fn read_files_combined(repo_root: &Path, rel_paths: &[&str]) -> String {
    let mut combined = String::new();
    for rel in rel_paths {
        let full = repo_root.join(rel);
        let content = fs::read_to_string(&full)
            .unwrap_or_else(|e| panic!("failed reading {}:{e}", full.display()));
        combined.push_str(&format!("\n<file path=\"{rel}\">\n{content}\n</file>\n"));
    }
    combined
}

fn build_scenarios() -> Vec<BenchmarkScenario> {
    vec![
        BenchmarkScenario {
            name: "SQLite-Vec Batch Mutation",
            query:"Add a transactional batch update query in sqlite-vec vector store",
            stack_filter:"rust",
            relevant_files: &["src/memory/store.rs","src/memory/mod.rs","src/models.rs"],
            baseline_agent_turns: 4,
            playbook:Playbook { 
                id: None,
                title: "Rust sqlite-vec Transactional Batch Update".to_string(),
                stack: "rust, sqlite, sqlite-vec,rusqlite".to_string(),
                summary: "Wrap multi-row rusqlite mutations in a single transaction with a prepared statement to keep playbooks and vec_playbooks consistent.".to_string(),
                template_code: "pub fn batch_update(&mut self, ids: &[i64]) -> Result<()> {\n   if ids.is_empty() { return Ok(()); }\n      let tx = self.conn.transaction()?;\n    { let mut stmt = tx.prepare(\"UPDATE playbooks SET usage_count + 1 WHERE id = ?1\")?; for id in ids {stmt.execute(params![id])?; } }\n      tx.commit()?;\n     Ok(())\n}".to_string(),
                gotchas: vec![
                    "Drop prepared Statement before calling tx.commit().".to_string(),
                    "Use zerocopy::AsBytes when binding &[f32] embeddings into vec_playbooks.".to_string(),
                ],
                usage_count: 1,
            }, 
        },
        BenchmarkScenario {
            name: "MCP JSON-RPC Tool Handler",
            query: "Register a new stdio JSON-RPC tool with typed argument parsing in MCP server",
            stack_filter: "rust",
            relevant_files: &["src/mcp.rs", "src/memory/mod.rs"],
            baseline_agent_turns: 3,
            playbook: Playbook {
                id: None,
                title: "Stdio MCP Server Typed Tool Pattern".to_string(),
                stack: "rust, mcp, tokio, serde".to_string(),
                summary: "Deserialize tool arguments into a dedicated serde struct, execute blocking SQLite/fastembed work via with_engine, and return tool_ok or tool_error.".to_string(),
                template_code: "#[derive(Deserialize)]\nstruct MyToolArgs { query: String, top_k: Option<usize> }\n\n\"my_tool\" => {\n    let parsed: MyToolArgs = serde_json::from_value(args)?;\n    let res = with_engine(state, db_path, move |eng| eng.recall(&parsed.query, parsed.top_k.unwrap_or(3))).await?;\n    tool_ok(format!(\"{} hits\", res.len()))\n}".to_string(),
                gotchas: vec![
                    "Write all diagnostic logs to stderr; stdout must only carry newline-delimited JSON-RPC frames.".to_string(),
                    "Keep tool schema in tool_definitions() in sync with the Deserialize struct.".to_string(),
                ],
                usage_count: 1,
            },
        },
        BenchmarkScenario {
            name: "Safe Workspace Context Scanner",
            query: "Scan local project manifests and directory tree while skipping secrets and build folders",
            stack_filter: "rust",
            relevant_files: &["src/context.rs", "src/config.rs"],
            baseline_agent_turns: 3,
            playbook: Playbook {
                id: None,
                title: "Safe Bounded Workspace Context Scanner".to_string(),
                stack: "rust, cli, filesystem".to_string(),
                summary: "Read only allowlisted manifest files, skip dotfiles and build dirs, block home/root scans, and cap depth and characters.".to_string(),
                template_code: "if is_unsafe_scan_root(root) { return Ok(ProjectContext::default()); }\nfor &name in MANIFEST_FILES {\n    if let Ok(text) = fs::read_to_string(root.join(name)) {\n        manifests.push((name.into(), text.chars().take(MAX_MANIFEST_CHARS).collect()));\n    }\n}".to_string(),
                gotchas: vec![
                    "Skip all entries starting with '.' so .env and .git are never read.".to_string(),
                    "Normalize Windows backslashes to '/' for consistent prompt paths.".to_string(),
                ],
                usage_count: 1,
            },
        },
        BenchmarkScenario {
            name: "Idempotent JSON Pack Export/Import",
            query: "Export filtered curated playbooks to portable JSON and import without duplicating titles",
            stack_filter: "rust",
            relevant_files: &["src/pack.rs", "src/cli.rs", "src/main.rs"],
            baseline_agent_turns: 4,
            playbook: Playbook {
                id: None,
                title: "Portable Versioned JSON Playbook Pack".to_string(),
                stack: "rust, serde, json, cli".to_string(),
                summary: "Serialize curated playbooks with a schema version field and deduplicate imports by normalized title with optional --overwrite.".to_string(),
                template_code: "let existing: HashMap<String, Playbook> = engine.list_curated()?.into_iter().map(|p| (p.title.trim().to_lowercase(), p)).collect();\n// Skip duplicates unless overwrite == true, batch-insert all new entries via save_playbooks_batch".to_string(),
                gotchas: vec![
                    "Export only list_curated() so raw [Code] repo chunks stay out of shared team packs.".to_string(),
                    "Preserve local usage_count when overwriting an existing playbook.".to_string(),
                ],
                usage_count: 1,
            },
        },
    ]
}

fn pct_reduction(baseline: usize, optimized: usize) -> f64 {
    if baseline == 0 {
        return 0.0;
    }
    ((baseline as f64 - optimized as f64) / baseline as f64) * 100.0
}

#[test]
fn benchmark_context_and_roundtrip_savings() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let full_src_tokens = collect_all_src_bytes(&repo_root.join("src")).div_ceil(4);

    let db_path = unique_temp_db("bench_offline");
    let mut engine = MemoryEngine::open(&db_path).expect("failed to open temp MemoryEngine");

    let scenarios = build_scenarios();
    for s in &scenarios {
        engine
            .save_playbook(&s.playbook)
            .expect("failed saving benchmark playbook");
    }

    let mut total_targeted_tokens = 0usize;
    let mut total_full_repo_tokens = 0usize;
    let mut total_remember_tokens = 0usize;
    let mut total_baseline_turns = 0usize;
    let mut total_remember_turns = 0usize;
    let mut total_recall_ms = 0.0f64;

    println!("\n=== remember-code API & Token Savings Benchmark (Real Repo Files) ===");
    println!(
        "| {:<32} | {:>10} | {:>12} | {:>13} | {:>9} | {:>9} | {:>8} |",
        "Scenario", "Full Repo", "Target Files", "remember-code", "vs Target", "vs Repo", "Recall"
    );

    println!(
        "|{:-<34}|{:-<12}|{:-<14}|{:-<15}|{:-<11}|{:-<11}|{:-<10}|",
        "", "", "", "", "", "", ""
    );

    for s in &scenarios {
        let targeted_context = read_files_combined(&repo_root, s.relevant_files);
        let targeted_tokens = estimate_tokens(&targeted_context);

        let filter = RecallFilter {
            repo: None,
            stack: Some(s.stack_filter.to_string()),
        };

        let start = Instant::now();
        let matches = engine
            .recall_filtered(s.query, 1, &filter)
            .expect("recall_filtered failed");

        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        total_recall_ms += elapsed_ms;

        let top = matches.first().expect("expected at least 1 recall match");
        assert!(
            top.distance < HIT_THRESHOLD,
            "scenario '{}' missed threshold: distance {:.4} >= {:.2}",
            s.name,
            top.distance,
            HIT_THRESHOLD
        );

        assert_eq!(
            top.playbook.title, s.playbook.title,
            "scenario '{}' recalled wrong playbook",
            s.name
        );

        let remember_payload = format_playbook_payload(&top.playbook);
        let remember_tokens = estimate_tokens(&remember_payload);

        let vs_target = pct_reduction(targeted_tokens, remember_tokens);
        let vs_repo = pct_reduction(full_src_tokens, remember_tokens);

        println!(
            "| {:<32} | {:>7} tk | {:>9} tk | {:>10} tk | {:>8.1}% | {:>8.1}% | {:>5.1} ms |",
            s.name,
            full_src_tokens,
            targeted_tokens,
            remember_tokens,
            vs_target,
            vs_repo,
            elapsed_ms
        );

        total_targeted_tokens += targeted_tokens;
        total_full_repo_tokens += full_src_tokens;
        total_remember_tokens += remember_tokens;
        total_baseline_turns += s.baseline_agent_turns;

        // 1 Local MCP recall (0 external API calls) + 1 final LLM generation call
        total_remember_turns += 1;
    }

    let overall_vs_target = pct_reduction(total_targeted_tokens, total_remember_tokens);
    let overall_vs_repo = pct_reduction(total_full_repo_tokens, total_remember_tokens);
    let turns_saved_pct = pct_reduction(total_baseline_turns, total_remember_turns);
    let avg_recall_ms = total_recall_ms / scenarios.len() as f64;

    println!("\n--- Aggregate Result ({} Tasks) ---", scenarios.len());

    println!(
        "Input Tokens (vs Targeted File Reads): {} -> {} ({:.1}% reduction)",
        total_targeted_tokens, total_remember_tokens, overall_vs_target
    );

    println!(
        "Input Tokens (vs Full Repo Context):   {} -> {} ({:.1}% reduction)",
        total_full_repo_tokens, total_remember_tokens, overall_vs_repo
    );

    println!(
        "LLM API Round-Trips (Agentic Workflow): {} -> {} ({:.1}% fewer API calls)",
        total_baseline_turns, total_remember_turns, turns_saved_pct
    );

    println!("External Embedding/Search API Calls:      0 (100% local fastembed + sqlite-vec)");
    println!(
        "Average Local Recall Latency:             {:.1} ms",
        avg_recall_ms
    );

    //Regression assertions so CI enforces real savings
    assert!(
        overall_vs_target >= 60.0,
        "Expected >= 60% token savings vs targeted file reads, got {:.1}%",
        overall_vs_target
    );

    assert!(
        overall_vs_repo >= 85.0,
        "Expected >= 85% token savings vs full repo context, got {:.1}%",
        overall_vs_repo
    );

    let _ = fs::remove_file(&db_path);
}

/// Optional live A/B test against an OpenAI-compatible API returning real `usage` token counts.
///
/// Run with:
///   $env:BENCH_API_KEY="your-key"
///   $env:BENCH_BASE_URL="https://api.groq.com/openai/v1"   # or OpenAI / OpenRouter base URL
///   $env:BENCH_MODEL="llama-3.3-70b-versatile"             # or gpt-4o-mini, etc.
///   cargo test --test api_savings_benchmark benchmark_live_llm_api_usage -- --ignored --nocapture

#[tokio::test]
#[ignore = "Calls a live LLM API; run manually with --ignored --nocapture"]
async fn benchmark_live_llm_api_usage() {
    let _ = dotenvy::dotenv();

    let api_key = std::env::var("BENCH_API_KEY")
        .or_else(|_| std::env::var("OPENAI_API_KEY"))
        .or_else(|_| std::env::var("GROQ_API_KEY"))
        .expect("Set BENCH_API_KEY (or OPENAI_API_KEY / GROQ_API_KEY) to run live API benchmark");

    let base_url =
        std::env::var("BENCH_BASE_URL").unwrap_or_else(|_| "https://api.openai.com/v1".to_string());
    let model = std::env::var("BENCH_MODEL").unwrap_or_else(|_| "gpt-4o-mini".to_string());

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let db_path = unique_temp_db("bench_live");
    let mut engine = MemoryEngine::open(&db_path).expect("failed to open temp MemoryEngine");

    let scenarios = build_scenarios();
    for s in &scenarios {
        engine.save_playbook(&s.playbook).unwrap();
    }

    let client = reqwest::Client::new();
    let endpoint = format!("{}/chat/completions", base_url.trim_end_matches('/'));

    let mut base_prompt_total = 0usize;
    let mut base_comp_total = 0usize;
    let mut mem_prompt_total = 0usize;
    let mut mem_comp_total = 0usize;

    println!("\n=== Live LLM API Usage Benchmark (Model: {model}) ===");
    println!(
        "| {:<32} | {:>12} | {:>13} | {:>11} | {:>11} |",
        "Scenario", "Base Prompt", "Mem Prompt", "Prompt Save", "Total Save"
    );
    println!(
        "|{:-<34}|{:-<14}|{:-<15}|{:-<13}|{:-<13}",
        "", "", "", "", ""
    );

    for s in &scenarios {
        let raw_files = read_files_combined(&repo_root, s.relevant_files);
        let filter = RecallFilter {
            repo: None,
            stack: Some(s.stack_filter.to_string()),
        };
        let top = engine.recall_filtered(s.query, 1, &filter).unwrap();
        let playbook_text = format_playbook_payload(&top[0].playbook);

        let (bp, bc) = call_chat_usage(
            &client,
            &endpoint,
            &api_key,
            &model,
            "You are a concise Rust engineer. Output only the requested function.",
            &format!(
                "Reference codebase files:\n{raw_files}\n\nTask: {}",
                s.query
            ),
        )
        .await;

        let (mp,mc) = call_chat_usage(
            &client,
            &endpoint,
            &api_key,
            &model,
            &format!(
                "You are a concise Rust engineer. Adapt this proved playbook. Output only the requested function.\n\n{playbook_text}"
            ),
            s.query,
        )
        .await;

        let prompt_save = pct_reduction(bp, mp);
        let total_save = pct_reduction(bp + bc, mp + mc);

        println!(
            "| {:<32} | {:>9} tk | {:>10} tk | {:>10.1}% | {:>10.1}% |",
            s.name, bp, mp, prompt_save, total_save
        );

        base_prompt_total += bp;
        base_comp_total += bc;
        mem_prompt_total += mp;
        mem_comp_total += mc;
    }

    let base_all = base_prompt_total + base_comp_total;
    let mem_all = mem_prompt_total + mem_comp_total;

    println!("\n--- Verified Live API Billing Totals ---");
    println!(
        "Prompt Tokens:     {} -> {} ({:.1}% saved)",
        base_prompt_total,
        mem_prompt_total,
        pct_reduction(base_prompt_total, mem_prompt_total)
    );

    println!(
        "Completion Tokens: {} -> {} ({:.1}% change)",
        base_comp_total,
        mem_comp_total,
        pct_reduction(base_comp_total, mem_comp_total)
    );

    print!(
        "Total API Tokens: {} -> {} ({:.1}% saved)",
        base_all,
        mem_all,
        pct_reduction(base_all, mem_all)
    );

    assert!(mem_prompt_total < base_prompt_total);
    let _ = fs::remove_file(&db_path);
}

async fn call_chat_usage(
    client: &reqwest::Client,
    endpoint: &str,
    api_key: &str,
    model: &str,
    system: &str,
    user: &str,
) -> (usize, usize) {
    let body = json!({
        "model":model,
        "temperature":0.0,
        "max_tokens":300,
        "messages":[
            {"role":"system","content":system},
            {"role":"user","content":user}
        ]
    });

    let resp = client
        .post(endpoint)
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .await
        .expect("LLM request failed");

    let status = resp.status();
    let payload: Value = resp.json().await.expect("invalid LLM JSON response");
    assert!(status.is_success(), "LLM API error ({status}): {payload}");

    let prompt_tokens = payload["usage"]["prompt_tokens"]
        .as_u64()
        .expect("missing usage.prompt_tokens") as usize;
    let completion_tokens = payload["usage"]["completion_tokens"]
        .as_u64()
        .expect("missing usage.completion_tokens") as usize;

    (prompt_tokens, completion_tokens)
}
