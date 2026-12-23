# AGENTS.md — `remember-code` Engineering Guide

`remember-code` is a local-first procedural memory engine, CLI coding assistant, and **Model Context Protocol (MCP)** server written in **Rust (2024 edition)**. It stores distilled engineering playbooks and chunked GitHub repository code locally using `sqlite-vec` and `fastembed` ONNX embeddings with zero external vector DB or embedding API calls.

If the `remember-code` MCP server is connected in your environment, call `recall_playbooks` with `stack: "rust"` before reading multiple source files so you reuse proven repo conventions and minimize token usage.

---

## Repository Map

```text
.github/workflows/release.yml  # Cross-platform release builds (Windows, macOS arm64, Linux x86_64)
scripts/
├── install.ps1                # Windows one-line installer + `remember-code connect`
└── install.sh                 # macOS (arm64) & Linux (x86_64) one-line installer
src/
├── lib.rs                     # Public library exports (re-exported for integration tests)
├── main.rs                    # CLI entrypoint; routes offline vs API-backed commands
├── cli.rs                     # Clap subcommands and argument structs
├── config.rs                  # Config wizard, env loading, DB path resolution (`REMEMBER_CODE_DB`)
├── connect.rs                 # Atomic MCP client registration (`antigravity`, `copilot`, `cursor`, `claude`, `windsurf`)
├── context.rs                 # Bounded, secret-safe workspace manifest & directory tree scanner
├── github.rs                  # GitHub API fetcher and code chunker
├── mcp.rs                     # JSON-RPC 2.0 stdio MCP server and tool handlers
├── pack.rs                    # Versioned `.json` team playbook export/import
├── models.rs                  # Shared `Playbook` and `SearchMatch` structs
├── agent/                     # LLM client, session distiller, XML file applier
└── memory/
    ├── mod.rs                 # `MemoryEngine`, `RecallFilter`, alias normalization, `HIT_THRESHOLD`
    └── store.rs               # `sqlite-vec` / `rusqlite` schema, transactions, vector queries
tests/
├── mcp_integration.rs         # Tag filter, workspace scanner, and full MCP stdio lifecycle tests
└── api_savings_benchmark.rs   # Offline token/latency benchmark + ignored live LLM API benchmark
```

---

## Build, Test & Verification Commands

Run these checks before considering any change complete:

```bash
# Run unit tests, MCP integration tests, and offline API-savings benchmark
cargo test

# Run only MCP JSON-RPC lifecycle, scanner, and alias-filter tests
cargo test --test mcp_integration

# Run the offline token & latency benchmark with full table output
cargo test --test api_savings_benchmark benchmark_context_and_roundtrip_savings -- --nocapture

# Static analysis and formatting checks
cargo clippy --all-targets
cargo fmt --check
```

### Live API Benchmark (Manual Only — Do Not Run in CI)

`benchmark_live_llm_api_usage` is marked `#[ignore]` and spends real API tokens. Only run it when explicitly asked to re-verify live provider billing:

```powershell
$env:BENCH_API_KEY="your-key"
$env:BENCH_BASE_URL="https://generativelanguage.googleapis.com/v1beta/openai"
$env:BENCH_MODEL="gemini-3.5-flash-lite"
cargo test --test api_savings_benchmark benchmark_live_llm_api_usage -- --ignored --nocapture
```

---

## Non-Negotiable Architecture Invariants

Violating any of these will break MCP clients, corrupt user data, or fail CI:

1. **MCP `stdout` Is Strictly JSON-RPC Only (`src/mcp.rs`):**
   * Never use `println!` or write non-JSON-RPC bytes to `stdout` in any code path reachable from `remember-code mcp`.
   * All diagnostic logging during MCP execution must go to `stderr` (`eprintln!`).
   * Keep `tool_definitions()` JSON schemas strictly synchronized with each tool's `Deserialize` argument struct.

2. **Offline Commands Must Never Require an LLM API Key (`src/main.rs`):**
   * `Config`, `Mcp`, `Scan`, `Connect`, `list`, `forget`, `forget-repo`, `forget-all-code`, `export`, `import`, `github --raw` and `Disconnect` must execute and return **before** `ensure_configured()` is called.
   * Users running `remember-code` purely as an MCP memory server must never be prompted for an OpenAI/Gemini/Groq key.

3. **Never Touch the User's Live Database in Tests (`REMEMBER_CODE_DB`):**
   * Live memory lives at `~/.remember_code/memory.db`.
   * Every test must isolate state in `std::env::temp_dir()` using a unique filename and pass it via `REMEMBER_CODE_DB` (for subprocess tests) or `MemoryEngine::open(&temp_path)`. Clean up temp files when done.

4. **`sqlite-vec` Transactional & Memory Safety (`src/memory/store.rs`):**
   * Wrap multi-row mutations (such as batch inserts, deletes, or `usage_count` increments) in a single `rusqlite` transaction so `playbooks` and `vec_playbooks` never drift out of sync.
   * Drop any prepared `Statement` before calling `tx.commit()`.
   * Bind `&[f32]` embeddings using `zerocopy::AsBytes`.
   * Auto-increment `usage_count` only on strong recall hits (`distance < HIT_THRESHOLD`, currently `1.15`).

5. **Short-Alias Stack Filter Boundary Safety (`src/memory/mod.rs`):**
   * Normalize stack aliases (`ts` ↔ `typescript`, `rs` ↔ `rust`, `py` ↔ `python`, `nextjs` ↔ `next.js`).
   * Short aliases (e.g., `rs`, `ts`, `py`, `go`, `c`) must use whole-tag matching—never naive substring matching—so `rs` does not match `cors` or `parser`.

6. **Secret-Safe Workspace Scanning (`src/context.rs`):**
   * Read only allowlisted manifest files (`Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, `Dockerfile`, etc.) with strict character caps (`MAX_MANIFEST_CHARS`).
   * Always skip dotfiles (`.env`, `.git`, `.ssh`), build artifacts (`target/`, `node_modules/`), and unsafe roots (home directory or filesystem root).
   * Normalize Windows backslashes (`\`) to `/` in prompt output.

7. **Atomic MCP Client Config Patching (`src/connect.rs`):**
   * Always write to a `.json.tmp` sibling file and atomically rename over the target config.
   * Preserve all unrelated keys and existing entries inside `"mcpServers"`.
   * Write the absolute binary path via `std::env::current_exe()` so GUI apps never fail with `$PATH` lookup errors.
   * Emit only `"command"` and `"args": ["mcp"]` (do **not** add a `"type"` field, which Google Antigravity rejects).

8. **Portable Pack Hygiene (`src/pack.rs`):**
   * `export` must only include curated playbooks (`list_curated()`), never raw `[Code]` GitHub chunks.
   * `import` must deduplicate by normalized title (`trim().to_lowercase()`) and preserve local `usage_count` when `--overwrite` is enabled.

9. **Platform & CI Constraints (`.github/workflows/release.yml`):**
   * `fastembed` depends on `ort-sys` (ONNX Runtime), which does **not** ship prebuilt binaries for Intel macOS (`x86_64-apple-darwin`). Supported release targets are `x86_64-pc-windows-msvc`, `aarch64-apple-darwin`, and `x86_64-unknown-linux-gnu`.
   * Keep archive filenames in `release.yml` matched exactly to `scripts/install.ps1` and `scripts/install.sh`.

---

## Code Style & Agent Workflow Rules

* **Prefer modular files over monolithic edits:** Keep domain logic in its module (`memory/`, `connect.rs`, `context.rs`, `pack.rs`, `mcp.rs`) and keep `main.rs` thin.
* **Preserve benchmark thresholds:** Do not bloat playbook payload formatting or degrade recall accuracy; `benchmark_context_and_roundtrip_savings` enforces `>= 60%` token reduction vs targeted files and `>= 85%` vs full repo.
* **Cross-platform paths:** Never hardcode `/` or `\` separators in filesystem code—use `PathBuf::join` and `dirs::home_dir()` / `dirs::config_dir()`.
* **Error handling:** Use `anyhow::Result` with `.with_context(...)` for file, network, and JSON errors so CLI messages stay actionable.
* **Zero unrequested dependencies:** Avoid adding new crates to `Cargo.toml` unless strictly necessary and compatible with all 3 release targets.
* **After making changes:** Run `cargo test` and verify all tests pass before reporting completion. If a change introduces a reusable pattern or fixes a subtle bug, consider distilling it into a playbook via `save_playbook`.