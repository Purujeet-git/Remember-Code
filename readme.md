# remember-code

A local-first, system-wide AI coding assistant and **Model Context Protocol (MCP)** memory server written in Rust with **procedural memory** and **GitHub repository indexing**.

Instead of starting from scratch on every prompt, `remember-code` distills your working solutions—and your existing GitHub projects—into compact, vector-indexed **Playbooks** and searchable code chunks stored locally on your machine. Whether you are working in your terminal or inside **Google Antigravity**, it recalls your proven patterns, adapts them to your current files, and evolves playbooks over time.

---

## Why `remember-code`?

Standard AI coding assistants are stateless—you end up re-explaining your preferred architecture, auth patterns, internal company conventions, and security gotchas in every new repo. `remember-code` builds a private, evolving engineering memory bank that lives globally in `~/.remember_code/` and becomes more useful the more you build with it.

---

## Features

- **Google Antigravity Integration (MCP over `stdio`):** Exposes your playbook and repository memory directly to Antigravity so its agents can recall proven templates before writing code, import reference GitHub repos, and save or evolve playbooks after solving bugs—with no external LLM API key required in MCP mode.
- **GitHub Reference Integration (Two Indexing Modes):**
  - **Distilled Playbooks:** Fetches a repository's directory tree, `README`, manifests, and core source files to extract 1–3 compact architectural playbooks per repo.
  - **Direct-to-Vector Full Codebase:** Splits eligible source files into overlapping line-bounded chunks (~1,200 chars) and batch-embeds them locally with zero LLM token usage—ideal for company or primary codebases whose conventions you want followed closely.
- **Large-Repo & Rate-Limit Safeguards:** Pre-scans GitHub trees to estimate file counts, vector chunks, duration, and `x-ratelimit-remaining`, automatically skips binaries/lockfiles/minified files and files over 100 KB, and prompts before indexing large repositories (>250 source files).
- **Repository-Scoped & Global Vector Recall:** Uses `fastembed` (local ONNX `AllMiniLML6V2` embeddings) and SQLite (`rusqlite` + `sqlite-vec`) to search across all saved knowledge or scope recall strictly to a specific repository (`repo` filter).
- **Playbook Evolution:** Running `save` (or `update_playbook` in Antigravity) after a memory hit updates and refines the existing playbook—merging new gotchas and incrementing usage count—instead of creating duplicates.
- **Concise Fast-Path & Real-Time Streaming:** On a memory hit, the CLI skips boilerplate tutorials, adapts your proven template directly, and streams responses token-by-token over Server-Sent Events (SSE).
- **Safe File Editing & Creation:** Parses `<file path="...">` blocks, blocks path traversal (`../`), previews `[CREATE]` / `[UPDATE]` diffs, and writes to disk only after `[y/N]` confirmation.
- **System-Wide Memory & Provider Agnostic:** Stores your database, cached ONNX model, session state, and credentials in `~/.remember_code/` with an interactive setup wizard for **Groq**, **OpenAI**, **Google Gemini**, **Local Ollama**, or any OpenAI-compatible endpoint.

---

## Tech Stack

| Layer | Technology |
| :--- | :--- |
| **Language & Runtime** | Rust (Edition 2024), Tokio |
| **Vector & Metadata Store** | SQLite (`rusqlite`) + `sqlite-vec` |
| **Local Embeddings** | `fastembed` (`AllMiniLML6V2` via ONNX Runtime) |
| **MCP Transport** | JSON-RPC 2.0 over `stdio` (`tokio::io`) |
| **GitHub & LLM Client** | `reqwest` (GitHub REST API v3 & SSE streaming) |
| **CLI & Config** | `clap`, `dirs`, `dotenvy` |

---

## Installation

### Prerequisites
- [Rust toolchain](https://rustup.rs/) (`cargo` and `rustc`)
- Ensure Cargo's binary directory (`~/.cargo/bin` on macOS/Linux or `%USERPROFILE%\.cargo\bin` on Windows) is in your `PATH`.

### Build & Install Globally

```bash
git clone [https://github.com/Purujeet-git/remember-code.git](https://github.com/Purujeet-git/remember-code.git)
cd remember-code
cargo install --path .
```

This installs the `remember-code` binary into your Cargo `PATH` so you can run it from any directory.

*(Tip: Run `remember-code list` once after installing so `fastembed` finishes downloading the `AllMiniLML6V2` model into `~/.remember_code/models` ahead of your first Antigravity session.)*

---

## Google Antigravity Setup (MCP Server)

`remember-code mcp` runs a local `stdio` MCP server that shares `~/.remember_code/memory.db` with the CLI. In MCP mode, Antigravity acts as the LLM, so you do not need to configure an external LLM API key first.

### 1. Register the MCP Server in Antigravity

Open Antigravity and navigate to:
- **Editor View:** **Agent Panel (`...`) → MCP Servers → Manage MCP Servers → View raw config** (or press `Ctrl+Shift+P` / `Cmd+Shift+P` and run **MCP: Manage MCP Servers**)
- **Agent Manager View:** **Customizations → Installed → MCP Servers**

Add `remember-code` to `~/.gemini/config/mcp_config.json`:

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

> **Windows PATH fallback:** If Antigravity cannot find `remember-code` after saving and refreshing, point `"command"` directly to the installed binary:
> ```json
> {
>   "mcpServers": {
>     "remember-code": {
>       "command": "C:\\Users\\<YOUR_USER>\\.cargo\\bin\\remember-code.exe",
>       "args": ["mcp"]
>     }
>   }
> }
> ```

Save `mcp_config.json` and click **Refresh** in **Manage MCP Servers**. `remember-code` will connect with 11 available tools.

### 2. Enable Automatic Recall & GitHub Onboarding (`GEMINI.md`)

1. In Antigravity, open **Agent Panel (`...`) → Customizations → Rules → `+ Global`** (opens `~/.gemini/GEMINI.md`).
2. Paste the following rules and save:

```markdown
## Procedural Memory (`remember-code`)
- Before implementing a non-trivial feature, boilerplate setup, or debugging a recurring error, call `recall_playbooks` with the task and tech stack.
- If a returned playbook has a STRONG HIT (`distance < 1.15`), follow its `template_code` and respect all listed `gotchas`.
- After solving a tricky bug or establishing a reusable pattern, either call `update_playbook` (if an existing playbook was used and improved) or offer to call `save_playbook` with a compact template (<40 lines) and concrete gotchas.
- **Company / Project-Scoped Recall:** When working inside a repository that was indexed into `remember-code` (or when the user asks to follow only a specific repo's conventions), pass the `repo` filter to `recall_playbooks`.
- **GitHub Reference Onboarding:** When the user asks to connect GitHub or import reference projects:
  1. Call `list_github_repos`. If no GitHub username is configured, ask the user for their GitHub username (and optional Personal Access Token for private repos) and save it with `save_github_config`.
  2. Present the repository list and ask which projects/products they want to use as references.
  3. For compact architectural summaries, call `inspect_github_repo` and save 1–3 playbooks via `save_playbook`.
  4. For full-code vector indexing, call `index_github_repo_code` with `confirm: false` first. Present the file count, chunk count, estimated time, and context-size impact—noting that large repositories (>250 files) can still be included if they are company or primary codebases whose patterns should be followed closely—and ask the user to confirm (`confirm: true`), distill instead, or skip.
```

### 3. Available MCP Tools

| Tool | Parameters | Purpose |
| :--- | :--- | :--- |
| `recall_playbooks` | `query`, `top_k?` (1–10, default 3), `repo?` | Vector-searches saved playbooks and code chunks (optionally scoped to `repo`), marking matches under `distance < 1.15` as `STRONG HIT`. |
| `save_playbook` | `title`, `stack`, `summary`, `template_code`, `gotchas?` | Embeds and stores a new reusable playbook in `~/.remember_code/memory.db`. |
| `update_playbook` | `id`, `title`, `stack`, `summary`, `template_code`, `gotchas?` | Evolves an existing playbook, merges new gotchas, re-embeds, and increments `usage_count`. |
| `list_playbooks` | *(none)* | Lists curated playbooks individually and summarizes indexed GitHub repositories by chunk count. |
| `forget_playbook` | `id` | Deletes a playbook and its vector entry by numeric ID. |
| `save_github_config` | `username`, `token?` | Saves `GITHUB_USERNAME` and optional `GITHUB_TOKEN` to `~/.remember_code/.env`. |
| `list_github_repos` | `username?` | Lists repositories for the configured or specified GitHub user. |
| `inspect_github_repo` | `repo` | Fetches directory tree, `README`, manifests, and core source files for distilling 1–3 playbooks. |
| `index_github_repo_code` | `repo`, `confirm?` (default `false`) | Previews file/chunk counts and rate limits (`confirm: false`), or batch-embeds all eligible source files directly into `sqlite-vec` (`confirm: true`). |
| `forget_github_repo` | `repo` | Removes all indexed raw-code vector chunks for a specific GitHub repository. |
| `forget_all_code` | *(none)* | Removes all indexed raw-code chunks across all GitHub repositories while keeping curated playbooks. |

### 4. Verify the MCP Server from the Terminal (Optional)

**PowerShell (Windows):**
```powershell
@'
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"0.1"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_playbooks","arguments":{}}}
'@ | remember-code mcp
```

**Bash / Zsh (macOS & Linux):**
```bash
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"0.1"}}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_playbooks","arguments":{}}}' \
  | remember-code mcp
```

---

## GitHub Reference Integration

You can import reference repositories either interactively from Antigravity or directly from your terminal:

```bash
# Interactive GitHub setup, repo selection, and mode choice (Distilled vs. Direct-to-Vector)
remember-code github

# Import specific repositories as distilled playbooks
remember-code github -r owner/repo1 -r owner/repo2

# Embed all eligible source code files directly into vector memory (0 LLM tokens)
remember-code github -r owner/repo1 --raw
```

### How Direct-to-Vector Indexing Works
- **Smart Filtering:** Automatically ignores `node_modules/`, `target/`, `.git/`, `.next/`, `dist/`, lockfiles, binary assets, minified bundles, and files larger than 100 KB.
- **Line-Aware Chunking:** Splits source files into ~1,200-character chunks with 4-line overlap so every part of a file fits within `AllMiniLML6V2`'s token window.
- **Large Repository Prompt (>250 files):** Flags large repos with estimated time and context-size impact so you can choose whether to index the entire codebase (recommended for primary or company repos), distill 1–3 compact playbooks instead, or skip it.
- **Idempotent Re-Indexing:** Re-indexing an updated repository automatically replaces its previous `[Code] owner/repo:` vectors without creating duplicates.

---

## Standalone CLI Quickstart

### 1. First-Run Setup
Run `remember-code config` (or any CLI command) to configure your AI provider, model, and API key—and optionally connect GitHub—in `~/.remember_code/.env`:

```bash
remember-code config
```

### 2. Ask & Apply Changes
Run `ask` from inside any project directory. Pass existing files with `-f` / `--file` to give the assistant direct editing context:

```bash
# Create new files
remember-code ask "Create an Express TypeScript JWT auth middleware in src/middleware/auth.ts"

# Edit existing files with context
remember-code ask -f src/server.ts "Add a /health endpoint and global error handler"
```

When the response finishes streaming, review the proposed `[CREATE]` / `[UPDATE]` list and press `y` to write the files to disk.

### 3. Save & Evolve Playbooks
If the solution worked well, distill it into your global memory bank:

```bash
remember-code save
```

- On a **Memory Miss**, `save` distills the session into a new compact playbook.
- On a **Memory Hit**, `save` evolves the matched playbook in place with new improvements and gotchas.

### 4. Manage Your Memory Bank

```bash
# List curated playbooks and grouped GitHub repository vector counts
remember-code list

# Connect GitHub and import reference repositories
remember-code github

# Remove a curated playbook by ID
remember-code forget <id>

# Remove all raw-code vectors for a specific GitHub repository
remember-code forget-repo <owner/repo>

# Remove all raw-code vectors across all GitHub repositories (keeps curated playbooks)
remember-code forget-all-code

# Start the stdio MCP server (used by Antigravity & MCP clients)
remember-code mcp
```

---

## Storage Layout

All global state is isolated in your home directory so your project repos stay clean:

```text
~/.remember_code/
├── .env               # LLM provider credentials and GITHUB_USERNAME / GITHUB_TOKEN
├── memory.db          # System-wide SQLite + sqlite-vec playbook & code vector database
├── last_session.json  # Cached last `ask` session for `save`
└── models/            # Local ONNX embedding model cache (downloaded once)
```

---

## Troubleshooting

- **First Antigravity tool call is slow or times out:** `fastembed` initializes lazily on the first tool call and may still be downloading `AllMiniLML6V2`. Run `remember-code list` once in your terminal to cache `~/.remember_code/models`, then retry.
- **GitHub API rate limit reached during `--raw` indexing:** Unauthenticated GitHub requests are capped at 60/hour. Add a Personal Access Token via `remember-code config` or `remember-code github` (or `save_github_config` in Antigravity) to raise the limit to 5,000 requests/hour.
- **Very large repository times out inside Antigravity:** MCP clients enforce per-tool-call timeouts. For repositories with 500+ source files, run `remember-code github -r owner/repo --raw` in your terminal—both share `~/.remember_code/memory.db`.
- **Antigravity skips `recall_playbooks`:** Confirm your global rule is enabled under **Agent Panel (`...`) → Customizations → Rules**, and start a fresh chat session so the rule loads.
- **`remember-code` not found when spawned by Antigravity:** Restart Antigravity after `cargo install --path .` or set `"command"` to the full executable path in `mcp_config.json`.

---

## Roadmap & Future Vision

`remember-code` continues to evolve as a local procedural memory layer for AI-assisted development:

- [x] **Google Antigravity MCP Integration:** Bidirectional `stdio` MCP server with automatic recall, playbook saving, and playbook evolution.
- [x] **GitHub Repository Integration:** Interactive repo selection, distilled architectural playbooks, direct-to-vector full-codebase indexing, and `repo`-scoped recall.
- [ ] **Auto-Increment `usage_count` on Strong Recall Hits:** Automatically increment `usage_count` whenever `recall` returns a match below `HIT_THRESHOLD` (`distance < 1.15`) so `list` ranks playbooks by actual reuse, not just manual updates.
- [ ] **Stack & Tag Filtering in `recall_playbooks`:** Add an optional `stack` parameter (e.g., `"rust"`, `"nextjs"`) alongside `repo` to scope semantic search results as playbook libraries grow.
- [ ] **Auto-Scanning Local Project Context:** Automatically detect `package.json`, `Cargo.toml`, `pyproject.toml`, and directory trees so you don't need to pass `-f` flags manually.
- [ ] **Team Playbook Sharing:** Export and import portable `.json` playbook packs (with optional sync) so engineering teams can share a unified, evolving memory bank.
- [ ] **Codebase Hygiene & MCP Integration Tests:** Clean up remaining unused imports/constants (`cargo fix --lib -p remember-code` and `src/main.rs`) and add automated JSON-RPC tests for `remember-code mcp`.

---

## License

MIT