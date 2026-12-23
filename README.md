# remember-code

[![npm](https://img.shields.io/npm/v/remember-code)](https://www.npmjs.com/package/remember-code)
[![crates.io](https://img.shields.io/crates/v/remember-code)](https://crates.io/crates/remember-code)
[![GitHub Release](https://img.shields.io/github/v/release/Purujeet-git/Remember-Code)](https://github.com/Purujeet-git/Remember-Code/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A local-first procedural memory engine, CLI coding assistant, and **Model Context Protocol (MCP)** server written in Rust.

`remember-code` stores distilled engineering **Playbooks** (reusable patterns, template code, and gotchas) alongside indexed **GitHub repository code chunks** in a local `sqlite-vec` vector database powered by local ONNX embeddings (`fastembed`). Instead of making your AI coding agent repeatedly search files and burn tens of thousands of input tokens rediscovering your conventions, `remember-code` recalls the exact proven pattern locally in **~7 ms** with **0 external embedding API calls**—cutting live billed LLM tokens by **94.5%**.

---

## Quick Install

Prebuilt native binaries are distributed for **Windows (`x86_64`)**, **macOS Apple Silicon (`aarch64`)**, and **Linux (`x86_64`)**. Running `remember-code connect` automatically registers the MCP server in detected clients (**Google Antigravity**, **Claude Code**,**Github Copilot**, **Cursor**, **Claude Desktop**, and **Windsurf**) and syncs recall-first rules into `GEMINI.md` and `CLAUDE.md`.

### Option 1: npm (Recommended — Zero Build Tools, No `postinstall` Scripts)

Installs only your platform's prebuilt native Rust binary via `optionalDependencies` (`@purujeet/remember-code-win32-x64`, `darwin-arm64`, `linux-x64`) so MCP clients launch the compiled binary directly with zero Node.js overhead:

```bash
npm install -g remember-code
remember-code connect
```

> **Note on `npx`:** One-off commands like `npx remember-code scan` work fine, but always install globally (`npm install -g remember-code`) before running `remember-code connect`. Running `npx remember-code connect` points your MCP config to an ephemeral `_npx` cache path that npm clears later (`remember-code` detects this and warns you automatically).

### Option 2: Rust (`cargo-binstall` or `crates.io`)

```bash
# Fast prebuilt binary download from GitHub Releases (~5 seconds)
cargo binstall remember-code
remember-code connect

# Or compile from source via crates.io
cargo install remember-code
remember-code connect
```

### Option 3: Standalone One-Line Installers (No Node or Rust Required)

Downloads the latest GitHub Release binary, adds `remember-code` to your `PATH`, and runs `remember-code connect` automatically.

**Windows (PowerShell):**
```powershell
irm https://raw.githubusercontent.com/Purujeet-git/Remember-Code/main/scripts/install.ps1 | iex
```

**macOS (Apple Silicon) & Linux (`x86_64`):**
```bash
curl -fsSL https://raw.githubusercontent.com/Purujeet-git/Remember-Code/main/scripts/install.sh | sh
```

### Option 4: Build from Source (Rust 2024 Edition)

```bash
git clone https://github.com/Purujeet-git/Remember-Code.git
cd Remember-Code
cargo install --path .
remember-code connect
```

> **API Key Note:** Using `remember-code` as an MCP memory server in Antigravity, Claude Code,Github Copilot, Cursor, Claude Desktop, or Windsurf requires **no external LLM API key**. Run `remember-code config` only if you also want to use the standalone `remember-code ask` / `save` CLI assistant or index private GitHub repositories.
>
> *Platform note:* Prebuilt binaries are not published for Intel macOS (`x86_64-apple-darwin`) because `ort-sys` (ONNX Runtime) does not distribute Intel Mac prebuilts.

---

## Verified Benchmarks: API & Token Savings

Measured across 4 real engineering tasks on this repository's own `src/` codebase (`tests/api_savings_benchmark.rs`), comparing standard raw-file context against a warm `remember-code` playbook recall.

### 1. Live Billed LLM API Usage (`gemini-3.5-flash-lite`)

Actual server-reported `usage.prompt_tokens` and `usage.completion_tokens` from live API calls:

| Scenario | Targeted Files (Prompt) | `remember-code` (Prompt) | Prompt Saved | Total Billed Saved |
| :--- | ---: | ---: | ---: | ---: |
| SQLite-Vec Batch Mutation | 5,936 tk | 232 tk | **96.1%** | **94.2%** |
| MCP JSON-RPC Tool Handler | 11,068 tk | 249 tk | **97.8%** | **96.7%** |
| Safe Workspace Context Scanner | 5,845 tk | 205 tk | **96.5%** | **91.9%** |
| Idempotent JSON Pack Export/Import | 6,915 tk | 187 tk | **97.3%** | **93.3%** |
| **Total (4 Tasks)** | **29,764 tk** | **873 tk** | **97.1%** | **94.5%** |

- **Prompt Tokens:** `29,764 → 873` (**97.1% saved**)
- **Completion Tokens:** `1,019 → 829` (**18.6% reduction** — distilled templates and gotchas produce tighter answers)
- **Total Billed API Tokens:** `30,783 → 1,702` (**94.5% saved**)

### 2. Offline Context, Round-Trip & Latency Benchmark (Real `src/` Files)

| Scenario | Full Repo | Target Files | `remember-code` | vs Target | vs Full Repo | Local Recall |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| SQLite-Vec Batch Mutation | 32,566 tk | 4,598 tk | 173 tk | **96.2%** | **99.5%** | 6.8 ms |
| MCP JSON-RPC Tool Handler | 32,566 tk | 9,790 tk | 186 tk | **98.1%** | **99.4%** | 7.1 ms |
| Safe Workspace Context Scanner | 32,566 tk | 4,361 tk | 155 tk | **96.4%** | **99.5%** | 6.4 ms |
| Idempotent JSON Pack Export/Import | 32,566 tk | 6,429 tk | 154 tk | **97.6%** | **99.5%** | 7.5 ms |

- **Input Tokens (vs Targeted File Reads):** `25,178 → 668` (**97.3% reduction**)
- **Input Tokens (vs Full Repo Context):** `130,264 → 668` (**99.5% reduction**)
- **Agentic LLM API Round-Trips:** `14 → 4` (**71.4% fewer API calls**)
- **External Embedding / Vector DB API Calls:** **0** (100% local `fastembed` ONNX + `sqlite-vec`)
- **Average Local Recall Latency:** **7.0 ms**

> **Methodology Note:** These benchmarks measure *warm-memory* workflows where recurring patterns have already been distilled locally or imported from a shared `.json` playbook pack. First-time exploratory debugging on unfamiliar code still benefits from reading full source files.

### Reproduce the Benchmarks Yourself

```bash
# Offline deterministic benchmark (free, 0 external API calls)
cargo test --test api_savings_benchmark benchmark_context_and_roundtrip_savings -- --nocapture

# Live OpenAI-compatible API benchmark (reads real provider usage billing)
# Set BENCH_API_KEY, BENCH_BASE_URL, and BENCH_MODEL first
cargo test --test api_savings_benchmark benchmark_live_llm_api_usage -- --ignored --nocapture
```

---

## Core Features

- **Local Semantic Memory & Zero Repo Bloat (`sqlite-vec` + `fastembed`):** 384-dimensional local ONNX embeddings and vector state live globally in `~/.remember_code/memory.db` (overrideable via `REMEMBER_CODE_DB`) and `~/.remember_code/fastembed_cache`. No cloud vector DB, no data leaving your machine, and no `.fastembed_cache/` folders dropped into your Git repositories.
- **Two-Tier Knowledge Architecture:**
  - **Curated Playbooks:** Reusable architectural patterns with summaries, template code, gotchas, and automatic `usage_count` tracking (incremented on every strong recall hit where `distance < 1.15`).
  - **Raw GitHub Code Index:** Chunked source code from your GitHub repositories for cross-project lookup.
- **One-Command MCP Auto-Connect & Agent Rule Syncing:** `remember-code connect` resolves its own absolute binary path (with a built-in warning if invoked from an ephemeral `npx` cache) and atomically patches MCP configs for **Google Antigravity**, **Claude Code**, **Github Copilot**,**Cursor**, **Claude Desktop**, and **Windsurf** without touching existing servers or hitting GUI `$PATH` bugs. For Antigravity and Claude Code, it also injects idempotent, marker-delimited recall-first instructions (`<!-- remember-code:start -->` … `<!-- remember-code:end -->`) into `GEMINI.md` and `CLAUDE.md`—preserving your existing rules and removing only the managed block on `disconnect`.
- **Multi-Channel Native Binary Distribution:** Install prebuilt Rust executables via **npm** (`optionalDependencies` with zero `postinstall` scripts), **`cargo-binstall`** (`crates.io`), or standalone **PowerShell / Shell** installers—all version-synced through automated GitHub Actions releases.
- **Scoped Recall Filtering with Alias Normalization:** Filter recall by `--repo` and comma-separated `--stack` tags (`ts` ↔ `typescript`, `rs` ↔ `rust`, `py` ↔ `python`, `nextjs` ↔ `next.js`) with whole-tag matching on short aliases to prevent false positives.
- **Safe Local Workspace Context Scanner:** Automatically detects project stack, safe manifests (`Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, `Dockerfile`), and directory structure while skipping `.env`, dotfiles, secrets, and build artifacts (`target/`, `node_modules/`, `.git/`).
- **Portable Team Playbook Packs:** Export curated playbooks (excluding raw `[Code]` repo chunks) to version-controlled `.json` files with optional `--stack` filtering and idempotent `import` (`--overwrite` updates in place while preserving local `usage_count`).

---

## MCP Server Setup & Auto-Connect

### Automatic Configuration (Recommended)

```bash
# Auto-detect and connect all installed MCP clients
remember-code connect

# Connect a specific client globally
remember-code connect antigravity   # ~/.gemini/config/mcp_config.json + ~/.gemini/GEMINI.md
remember-code connect claude-code   # ~/.claude.json + ~/.claude/CLAUDE.md
remember-code connect cursor        # ~/.cursor/mcp.json
remember-code connect claude        # Claude Desktop config
remember-code connect windsurf      # ~/.codeium/windsurf/mcp_config.json

# Write workspace-local config & rules instead of global
remember-code connect antigravity --local   # .agents/mcp_config.json + ./GEMINI.md
remember-code connect claude-code --local   # .mcp.json + ./CLAUDE.md
remember-code connect cursor --local        # .cursor/mcp.json

# Cleanly remove remember-code MCP entries and managed rule blocks
remember-code disconnect antigravity
remember-code disconnect claude-code
remember-code disconnect --all
```

### Supported Clients & Synced Files

| Client | CLI Target | Global MCP Config | Workspace (`--local`) Config | Auto-Synced Rules File |
| :--- | :--- | :--- | :--- | :--- |
| **Google Antigravity** | `antigravity` | `~/.gemini/config/mcp_config.json` | `.agents/mcp_config.json` | `~/.gemini/GEMINI.md` / `./GEMINI.md` |
| **Claude Code** | `claude-code` | `~/.claude.json` *(or `$CLAUDE_CONFIG_DIR/.claude.json`)* | `.mcp.json` | `~/.claude/CLAUDE.md` / `./CLAUDE.md` |
| **GitHub Copilot** | `copilot` | `~/.copilot/mcp-config.json` *(or `$COPILOT_HOME/mcp-config.json`)* | `.mcp.json` | `~/.copilot/copilot-instructions.md` / `.github/copilot-instructions.md` |
| **Cursor** | `cursor` | `~/.cursor/mcp.json` | `.cursor/mcp.json` | — |
| **Claude Desktop** | `claude` | OS config dir `Claude/claude_desktop_config.json` | *(Global only)* | — |
| **Windsurf** | `windsurf` | `~/.codeium/windsurf/mcp_config.json` | *(Global only)* | — |

### Claude Code Quick Notes

- **Native CLI alternative:** You can also register the server directly through Claude Code's own CLI:
  ```bash
  claude mcp add --scope user --transport stdio remember-code -- remember-code mcp
  ```
- **Verify connection:** Run `claude mcp list` in your terminal (look for `✔ Connected`) or `/mcp` inside an active Claude Code session.
- **Project-scoped approval:** When using `remember-code connect claude-code --local` (`.mcp.json`), Claude Code prompts for one-time approval the first time you open `claude` in that repo. Global installs (`~/.claude.json`) connect immediately.

### Manual Configuration

If you prefer manual setup, add `remember-code` to your client's MCP JSON file:

```json
{
  "mcpServers": {
    "remember-code": {
      "command": "remember-code",
      "args": ["mcp"]
    }
  }
}
```

### Exposed MCP Tools

| Tool | Description |
| :--- | :--- |
| `recall_playbooks` | Semantic search over playbooks and indexed code with optional `repo`, `stack`, and `top_k` filters; auto-increments `usage_count` on strong hits (`distance < 1.15`). |
| `save_playbook` | Save a new curated playbook with stack tags, summary, template code, and gotchas. |
| `update_playbook` | Update/evolve an existing playbook by ID. |
| `list_playbooks` | List curated playbooks (ranked by usage) and indexed repositories. |
| `forget_playbook` | Delete a playbook by ID. |
| `forget_github_repo` | Remove all indexed raw-code chunks for a specific GitHub repository. |
| `save_github_config` | Save GitHub username and optional Personal Access Token to `~/.remember_code/.env`. |
| `list_github_repos` | List accessible GitHub repositories available for indexing. |
| `inspect_github_repo` | Fetch a repo's tree, README, manifests, and key source files for playbook distillation. |
| `index_github_repo_code` | Fetch, chunk, embed locally, and index a GitHub repository into `sqlite-vec` (supports `confirm` preview and `max_files` cap). |

---

## CLI Usage

### Ask & Distill Playbooks

```bash
# Configure LLM provider & optional GitHub token for CLI usage
remember-code config

# Ask with auto-scanned local project context + semantic memory recall
remember-code ask "Add JWT bearer middleware to Axum router"

# Scope recall by stack or indexed repository
remember-code ask "Add rate limiting" --stack "typescript, express"
remember-code ask "How did we structure batch updates?" --repo "Purujeet-git/Remember-Code"

# Pass explicit files or disable local auto-scanning
remember-code ask "Refactor auth handler" -f src/auth.rs --no-scan

# Distill the last session into a new playbook (or evolve the matched playbook)
remember-code save
```

### Inspect Workspace Context

```bash
# Preview detected stack, safe manifests, and directory tree (0 LLM tokens spent)
remember-code scan
remember-code scan path/to/project
```

### Manage Playbooks & GitHub Index

```bash
# List curated playbooks (sorted by usage_count) and indexed GitHub repos
remember-code list

# Index repositories from GitHub
remember-code github

# Delete a playbook, a single indexed repo, or all raw code chunks
remember-code forget <id>
remember-code forget-repo owner/repo
remember-code forget-all-code
```

### Team Playbook Sharing (`.json` Packs)

```bash
# Export all curated playbooks to a portable JSON pack (skips raw [Code] chunks)
remember-code export team-playbooks.json --description "Core backend conventions"

# Export only a specific stack
remember-code export rust-pack.json --stack "rust"

# Import a shared pack (skips matching titles by default)
remember-code import team-playbooks.json

# Update existing playbooks in place while preserving local usage_count
remember-code import team-playbooks.json --overwrite
```

---

## Architecture

```text
AGENTS.md                      # Repository invariants & guide for AI coding agents
SKILLS.md                      # Step-by-step agent engineering workflows per subsystem
LICENSE                        # MIT license
.github/workflows/
└── release.yml                # Cross-platform GitHub Releases + idempotent npm publishing
npm/remember-code/
├── package.json               # Multi-platform npm wrapper using optionalDependencies
└── bin/remember-code.mjs      # Thin Node launcher resolving the native OS binary
scripts/
├── install.ps1                # Windows one-line installer + MCP auto-connect
└── install.sh                 # macOS (arm64) & Linux (x86_64) one-line installer
src/
├── main.rs                    # CLI entrypoint and command orchestration
├── cli.rs                     # Clap subcommands and argument parsing
├── config.rs                  # Setup wizard, env loading, and DB path resolution
├── connect.rs                 # Atomic MCP auto-connect, npx guard & GEMINI.md / CLAUDE.md sync
├── context.rs                 # Bounded, secret-safe workspace manifest & tree scanner
├── github.rs                  # GitHub API fetcher and code chunker
├── mcp.rs                     # JSON-RPC 2.0 stdio MCP server
├── pack.rs                    # Versioned portable JSON playbook export/import
├── models.rs                  # Playbook and SearchMatch domain models
├── agent/                     # LLM client, session distiller, and XML file applier
└── memory/                    # Global fastembed ONNX cache, sqlite-vec store, RecallFilter
tests/
├── mcp_integration.rs         # Tag filter, workspace scanner, and MCP lifecycle tests
└── api_savings_benchmark.rs   # Offline & live-API token and round-trip benchmarks
```

---

## Testing & Verification

```bash
# Run the full integration and offline benchmark suite
cargo test

# Run MCP JSON-RPC lifecycle, scanner, and alias-filter tests only
cargo test --test mcp_integration
```

All tests isolate state via `REMEMBER_CODE_DB` in temporary files so your live `~/.remember_code/memory.db` is never touched.

---

## Completed Milestones

- [x] Local-first `sqlite-vec` + `fastembed` ONNX vector store with global `~/.remember_code/fastembed_cache` (zero repo bloat)
- [x] Auto-increment `usage_count` on strong recall hits (`distance < 1.15`)
- [x] Scoped `--repo` and `--stack` filtering with normalized aliases and short-tag boundary safety
- [x] Secret-safe local project context scanner (`Cargo.toml`, `package.json`, `pyproject.toml`, directory tree)
- [x] Portable `.json` team playbook export/import packs with idempotent `--overwrite`
- [x] One-command MCP auto-connect (`remember-code connect`) for Google Antigravity, Claude Code, Cursor, Claude Desktop, and Windsurf with ephemeral `npx` path protection
- [x] Automatic marker-based `GEMINI.md` and `CLAUDE.md` rule syncing with clean `disconnect` teardown
- [x] Automated MCP JSON-RPC integration suite and verified offline + live-API token savings benchmarks
- [x] Cross-platform GitHub Release pipeline (`Windows x86_64`, `macOS arm64`, `Linux x86_64`) and one-line installers
- [x] Published on `crates.io` with `cargo-binstall` prebuilt binary metadata
- [x] Multi-platform `npm` distribution (`remember-code` + scoped OS binary `optionalDependencies`) with automated CI publishing
- [x] Agent-ready repository documentation (`AGENTS.md` and `SKILLS.md`)

---

## License

MIT — see [LICENSE](LICENSE).