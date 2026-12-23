use remember_code::context::scan_directory;
use remember_code::memory::matches_stack_filter;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

fn unique_temp_path(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("remember_code_{name}_{nanos}"))
}

fn run_mcp_session(db_path: &PathBuf, requests: &[Value]) -> Vec<Value> {
    let bin = env!("CARGO_BIN_EXE_remember-code");
    let mut child = Command::new(bin)
        .arg("mcp")
        .env("REMEMBER_CODE_DB", db_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn remember-code mcp");

    {
        let stdin = child.stdin.as_mut().expect("failed to open stdin");
        for req in requests {
            writeln!(stdin, "{}", serde_json::to_string(req).unwrap()).unwrap();
        }
    }

    let output = child
        .wait_with_output()
        .expect("failed waiting on mcp process");
    assert!(
        output.status.success(),
        "mcp exited with error: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("invalid JSON-RPC response line"))
        .collect()
}

#[test]
fn stack_filter_avoids_short_alias_false_positives() {
    assert!(matches_stack_filter("typescript, nodejs", "ts"));
    assert!(matches_stack_filter("ts,react", "typescript"));
    assert!(matches_stack_filter("rust, tokio", "rs"));
    assert!(!matches_stack_filter(
        "python, fastapi, agents, yaml",
        "typescript"
    ));
    assert!(!matches_stack_filter("python, parsers, fastapi", "rust"));
}

#[test]
fn context_scanner_reads_manifests_and_skips_secrets() {
    let dir = unique_temp_path("scan");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();

    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"n[dependencies]\ntokio = \"1\"\n",
    )
    .unwrap();
    fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
    fs::write(dir.join(".env"), "API_KEY=super-secret").unwrap();
    fs::write(dir.join("node_modules/pkg/index.js"), "export {}").unwrap();

    let ctx = scan_directory(&dir).unwrap();
    let prompt = ctx.format_for_prompt();

    assert!(ctx.detected_stack.contains(&"rust".to_string()));
    assert!(ctx.detected_stack.contains(&"tokio".to_string()));
    assert!(prompt.contains("src/main.rs"));
    assert!(!prompt.contains(".env"));
    assert!(!prompt.contains("super-secret"));
    assert!(!prompt.contains("node_modules"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_jsonrpc_full_lifecycle() {
    let db_path = unique_temp_path("mcp_test.db");

    let requests = vec![
        json!({
            "jsonrpc":"2.0",
            "id":1,
            "method":"initialize",
            "params":{
                "protocolVersion":"2024-11-05",
                "capabilities":{},
                "clientInfo":{"name":"integration-test","version":"0.1"}
            }
        }),
        json!({
            "jsonrpc":"2.0",
            "id":2,
            "method":"tools/list"
        }),
        json!({
            "jsonrpc":"2.0",
            "id":3,
            "method":"tools/call",
            "params":{
                "name":"save_playbook",
                "arguments":{
                    "title":"Axum JWT Auth Middleware",
                    "stack":"rust,axum,jwt",
                    "summary":"Verify, bearer JWT tokens in an Axum middleware layer.",
                    "template_code":"pub async fn auth_layer(req: Request, next: Next) -> Result<Response, StatusCode> { Ok(next.run(req).await) }",
                    "gotchas":["Reject alg=none tokens"]
                }
            }
        }),
        json!({
            "jsonrpc":"2.0",
            "id":4,
            "method":"tools/call",
            "params":{
                "name":"recall_playbooks",
                "arguments":{
                    "query":"Axum JWT bearer authentication middleware",
                    "stack":"rs",
                    "top_k":2
                }
            }
        }),
        json!({
            "jsonrpc":"2.0",
            "id":5,
            "method":"tools/call",
            "params":{
                "name":"recall_playbooks",
                "arguments":{
                    "query":"Axum JWT bearer authentication middleware",
                    "stack":"python",
                    "top_k":2
                }
            }
        }),
        json!({
            "jsonrpc":"2.0",
            "id":6,
            "method":"tools/call",
            "params":{
                "name":"forget_playbook",
                "arguments":{"id":1}
            }
        }),
        json!({
            "jsonrpc":"2.0",
            "id":7,
            "method":"tools/call",
            "params":{
                "name":"list_playbooks",
                "arguments":{}
            }
        }),
        json!({
            "jsonrpc":"2.0",
            "id":8,
            "method":"unknown/method"
        }),
    ];

    let responses = run_mcp_session(&db_path, &requests);
    assert_eq!(responses.len(), 8);

    // 1. initialize
    assert_eq!(
        responses[0]["result"]["serverInfo"]["name"],
        "remember-code"
    );

    // 2. tools/list

    let tools = responses[1]["result"]["tools"].as_array().unwrap();
    let tool_names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    for expected in [
        "recall_playbooks",
        "save_playbook",
        "update_playbook",
        "list_playbooks",
        "forget_playbook",
        "list_github_repos",
        "index_github_repo_code",
    ] {
        assert!(tool_names.contains(&expected), "missing tool: {expected}");
    }

    // 3. save_playbook
    assert_eq!(responses[2]["result"]["isError"], false);

    // 4. recall_playbooks with matching stack ("rs") increments usage_count to 2x
    let recall_text = responses[3]["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(recall_text.contains("Axum JWT Auth Middleware"));
    assert!(recall_text.contains("STRONG HIT"));
    assert!(recall_text.contains("used 2x"));

    //5. recall_playbooks with mismatched stack ("python") returns empty
    let miss_text = responses[4]["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(miss_text.contains("No matching playbooks found"));

    //6. forget_playbook
    assert_eq!(responses[5]["result"]["isError"], false);

    // 7. list_playbooks is empty again
    let list_text = responses[6]["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(!list_text.contains("Axum JWT Auth Middleware"));

    // 8. unknown method returns JSON-RPC -32601 error
    assert_eq!(responses[7]["error"]["code"], -32601);

    let _ = fs::remove_file(&db_path);
}
