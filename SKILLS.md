# SKILLS.md — Agent Engineering Workflows for `remember-code`

Reusable task procedures for coding agents making targeted changes to `remember-code`. Follow the matching skill whenever modifying a subsystem.

---

## Skill 1: Add or Modify an MCP Tool

**Use when:** Adding a new JSON-RPC tool, changing tool parameters, or altering MCP response formatting in `src/mcp.rs`.

### Procedure
1. **Define typed arguments:** Add or update a `#[derive(Deserialize)]` struct for the tool's parameters in `src/mcp.rs`.
2. **Update schema discovery:** Add or update the matching JSON Schema entry in `tool_definitions()` so MCP clients see exact property names, types, and `required` fields.
3. **Implement the handler:**
   * Route the tool name inside the `tools/call` match block.
   * Execute blocking SQLite or `fastembed` operations inside the existing blocking wrapper (`with_engine`), never directly on the async stdio loop.
   * Return structured MCP results using `tool_ok(...)` / `tool_error(...)`.
   * Verify zero `println!` statements exist anywhere in the call chain (log only to `stderr`).
4. **Update integration tests (`tests/mcp_integration.rs`):**
   * Update tool count/name assertions in `mcp_jsonrpc_full_lifecycle` if adding a tool.
   * Add a JSON-RPC request/response check exercising both valid input and an edge/miss case.
   * Ensure `responses.len()` matches the exact count of `requests` sent.
5. **Verify:**
   ```bash
   cargo test --test mcp_integration
   ```

---

## Skill 2: Add a New CLI Subcommand

**Use when:** Introducing or modifying a user-facing `remember-code <subcommand>`.

### Procedure
1. **Register the command (`src/cli.rs`):** Add the variant and doc comment (used for `--help`) to `pub enum Commands`, using `clap` attributes and `ValueEnum` for finite choices.
2. **Implement domain logic in a module:** Put logic inside `src/<module>.rs` and expose it from `src/lib.rs` so integration tests can call it directly without spawning a subprocess.
3. **Wire routing in `src/main.rs`:**
   * **Offline commands** (no LLM API needed: e.g., `scan`, `connect`, `disconnect`, `mcp`, `config`): Handle and `return Ok(())` **above** `ensure_configured()`, and add the variant to the `unreachable!()` arm in the main `match`.
   * **Memory / LLM commands:** Handle inside the main `match cli.command` after `ensure_configured()`.
4. **Update docs:** Add usage examples to `README.md` under **CLI Usage**.
5. **Verify:**
   ```bash
   cargo test
   cargo run -- <subcommand> --help
   ```

---

## Skill 3: Modify `sqlite-vec` Storage or Recall Filtering

**Use when:** Changing database tables, vector search queries, `usage_count` tracking, or `--stack` / `--repo` filtering in `src/memory/`.

### Procedure
1. **Check backwards compatibility:** Existing users have `~/.remember_code/memory.db`. Prefer additive schema migrations (`CREATE TABLE IF NOT EXISTS`, `ALTER TABLE` guarded by column check) over destructive schema changes.
2. **Keep vector and metadata tables atomic (`src/memory/store.rs`):**
   * Perform inserts, updates, and deletes touching both `playbooks` and `vec_playbooks` inside a single `rusqlite::Transaction`.
   * Scope any `tx.prepare(...)` inside `{ ... }` so the `Statement` drops before `tx.commit()`.
   * Serialize `&[f32]` vectors with `zerocopy::AsBytes`.
3. **Preserve alias & threshold semantics (`src/memory/mod.rs`):**
   * Keep `HIT_THRESHOLD` (`1.15`) consistent between CLI, MCP `recall_playbooks`, and benchmark assertions.
   * When adding new stack aliases, ensure short tags (<= 3 chars) still require whole-token boundary matches.
4. **Verify:**
   ```bash
   cargo test --test mcp_integration
   cargo test --test api_savings_benchmark benchmark_context_and_roundtrip_savings -- --nocapture
   ```
   Confirm `stack_filter_avoids_short_alias_false_positives` passes and recall latency / token savings stay above the regression assertions (`>= 60%` vs targeted files, `>= 85%` vs full repo).

---

## Skill 4: Add or Update an MCP Client in `remember-code connect`

**Use when:** Supporting a new IDE/agent client or fixing a config file path in `src/connect.rs`.

### Procedure
1. **Extend `McpClient` (`src/connect.rs`):**
   * Add the variant to `McpClient` (`#[derive(ValueEnum)]`).
   * Add `display_name()`, `reload_hint()`, and include it in `McpClient::all()`.
2. **Map global & local paths (`config_path`):**
   * Use `dirs::home_dir()` / `dirs::config_dir()` (never hardcoded OS paths).
   * Explicitly `bail!` with a helpful message if `--local` is passed for a client without workspace-local configs.
3. **Implement auto-detection (`is_client_detected`):**
   * Check whether the config file or its parent app config folder exists so `remember-code connect` (no args) does not create stray folders for uninstalled apps.
4. **Verify atomic patching:**
   * Confirm `connect_to_path` preserves existing sibling keys in `mcpServers` and writes via `write_json_atomic`.
   * Test `connect` and `disconnect` against a temporary path (never clobbering user configs during tests).
5. **Verify:**
   ```bash
   cargo test
   ```

---

## Skill 5: Modify Workspace Context Scanning or JSON Pack Sharing

**Use when:** Adding manifest types to `src/context.rs` or changing `.json` pack export/import rules in `src/pack.rs`.

### Procedure
* **For `src/context.rs`:**
  1. Only add non-secret project manifests (never `.env*`, credentials, keys, or lockfiles that blow up token budgets).
  2. Enforce `MAX_MANIFEST_CHARS`, bounded directory traversal depth, dotfile skipping, and `is_unsafe_scan_root`.
  3. Confirm `context_scanner_reads_manifests_and_skips_secrets` passes in `tests/mcp_integration.rs`.
* **For `src/pack.rs`:**
  1. Keep the pack schema versioned (`version` field) and backwards-compatible on read.
  2. Ensure `export` calls `list_curated()` so raw `[Code]` GitHub repo chunks are never leaked into shared team packs.
  3. Ensure `import` deduplicates on `title.trim().to_lowercase()` and preserves local `usage_count` under `--overwrite`.
* **Verify:**
  ```bash
  cargo test
  ```

---

## Skill 6: Update Cross-Platform Releases & Installers

**Use when:** Updating `.github/workflows/release.yml`, `scripts/install.ps1`, `scripts/install.sh`, or cutting a new `vX.Y.Z` release.

### Procedure
1. **Verify target matrix (`.github/workflows/release.yml`):**
   * Keep targets restricted to platforms with `ort-sys` prebuilt binaries:
     * `windows-latest` → `x86_64-pc-windows-msvc` → `remember-code-windows-x86_64.zip`
     * `macos-latest` → `aarch64-apple-darwin` → `remember-code-macos-aarch64.tar.gz`
     * `ubuntu-latest` → `x86_64-unknown-linux-gnu` → `remember-code-linux-x86_64.tar.gz`
   * Double-check YAML indentation and `generate_release_notes: true`.
2. **Verify installer asset parity:**
   * Confirm `$Asset` in `scripts/install.ps1` and `ASSET` cases in `scripts/install.sh` match the exact filenames uploaded by `release.yml`.
3. **Pre-tag validation:**
   ```bash
   cargo test
   cargo clippy --all-targets
   ```
4. **Release tagging:**
   * Bump `version` in `Cargo.toml` for new releases (e.g., `0.1.1`).
   * Commit changes, push `main`, then create and push a lowercase `v`-prefixed tag (`git tag v0.1.1 && git push origin v0.1.1`).