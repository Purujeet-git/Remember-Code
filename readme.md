# remember-code

A local-first, system-wide AI coding assistant and **Model Context Protocol (MCP)** memory server written in Rust with **procedural memory**.

Instead of starting from scratch on every prompt, `remember-code` distills your working solutions into compact, vector-indexed **Playbooks** stored locally on your machine. Whether you are working in your terminal or inside **Google Antigravity**, it recalls your proven patterns, adapts them to your current files, and evolves playbooks over time.

---

## Why `remember-code`?

Standard AI coding assistants are stateless—you end up re-explaining your preferred architecture, auth patterns, and security gotchas in every new repo. `remember-code` builds a private, evolving engineering memory bank that lives globally in `~/.remember_code/` and gets faster and sharper the more you use it.

---

## Features

- **Google Antigravity Integration (MCP over `stdio`):** Exposes your playbook memory directly to Antigravity so its agents automatically recall proven templates before writing code and save or evolve playbooks after solving bugs—with zero external LLM API key required in MCP mode.
- **Local Vector Recall:** Uses `fastembed` (local ONNX `AllMiniLML6V2` embeddings) and SQLite (`rusqlite` + `sqlite-vec`) to match prompts against your saved playbooks with zero cloud vector DB required.
- **Playbook Evolution:** Running `save` (or `update_playbook` in Antigravity) after a memory hit updates and refines the existing playbook—merging new gotchas and incrementing usage count—instead of creating duplicates.
- **Concise Fast-Path:** On a memory hit, the LLM skips boilerplate tutorials and adapts your proven template directly.
- **Real-Time Streaming:** Streams CLI responses token-by-token over Server-Sent Events (SSE).
- **Safe File Editing & Creation:** Parses `<file path="...">` blocks, blocks path traversal (`../`), previews `[CREATE]` / `[UPDATE]` diffs, and writes to disk only after `[y/N]` confirmation.
- **System-Wide Memory:** Stores your database, cached ONNX model, session state, and config in `~/.remember_code/` so playbooks learned in one repo are immediately available everywhere.
- **Provider Agnostic:** Built-in interactive setup wizard for **Groq**, **OpenAI**, **Google Gemini**, **Local Ollama**, or any custom OpenAI-compatible endpoint.

---

## Tech Stack

| Layer | Technology |
| :--- | :--- |
| **Language & Runtime** | Rust (Edition 2024), Tokio |
| **Vector & Metadata Store** | SQLite (`rusqlite`) + `sqlite-vec` |
| **Local Embeddings** | `fastembed` (`AllMiniLML6V2` via ONNX Runtime) |
| **MCP Transport** | JSON-RPC 2.0 over `stdio` (`tokio::io`) |
| **LLM Streaming** | `reqwest` + `futures-util` (SSE) |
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

`remember-code mcp` runs a local `stdio` MCP server that shares `~/.remember_code/memory.db` with the CLI. In MCP mode, Antigravity acts as the LLM, so you do not need to run `remember-code config` first.

### 1. Register the MCP Server in Antigravity

Open Antigravity and go to:
**Agent Panel (`...`) → MCP Servers → Manage MCP Servers → View raw config** (`~/.gemini/config/mcp_config.json`)

Add `remember-code` to `mcpServers`:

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

Save `mcp_config.json` and click **Refresh** in **Manage MCP Servers**. `remember-code` will connect with 5 available tools.

### 2. Enable Automatic Recall with a Global Rule (`GEMINI.md`)

1. In Antigravity, open **Agent Panel (`...`) → Customizations → Rules → `+ Global`** (opens `~/.gemini/GEMINI.md`).
2. Paste the following rule and save:

```markdown
## Procedural Memory (`remember-code`)
- Before implementing a non-trivial feature, boilerplate setup, or debugging a recurring error, call `recall_playbooks` with the task and tech stack.
- If a returned playbook has a STRONG HIT (`distance < 1.15`), follow its `template_code` and respect all listed `gotchas`.
- After solving a tricky bug or establishing a reusable pattern, either call `update_playbook` (if an existing playbook was used and improved) or offer to call `save_playbook` with a compact template (<40 lines) and concrete gotchas.
```

### 3. Available MCP Tools

| Tool | Parameters | Purpose |
| :--- | :--- | :--- |
| `recall_playbooks` | `query`, `top_k?` (1–10, default 3) | Vector-searches saved playbooks and marks matches under `distance < 1.15` as `STRONG HIT`. |
| `save_playbook` | `title`, `stack`, `summary`, `template_code`, `gotchas?` | Embeds and stores a new reusable playbook in `~/.remember_code/memory.db`. |
| `update_playbook` | `id`, `title`, `stack`, `summary`, `template_code`, `gotchas?` | Evolves an existing playbook, merges new gotchas, re-embeds, and increments `usage_count`. |
| `list_playbooks` | *(none)* | Lists all saved playbooks ordered by `usage_count` and recency. |
| `forget_playbook` | `id` | Deletes a playbook and its vector entry by numeric ID. |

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

## Standalone CLI Quickstart

### 1. First-Run Setup
Run `remember-code config` (or any CLI command) to configure your AI provider, model, and API key in `~/.remember_code/.env`:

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
# List all saved playbooks
remember-code list

# Remove a playbook by ID
remember-code forget <id>

# Start the stdio MCP server (used by Antigravity & MCP clients)
remember-code mcp
```

---

## Storage Layout

All global state is isolated in your home directory so your project repos stay clean:

```text
~/.remember_code/
├── .env               # LLM provider, base URL, model, and API key (CLI mode)
├── memory.db          # System-wide SQLite + sqlite-vec playbook database
├── last_session.json  # Cached last `ask` session for `save`
└── models/            # Local ONNX embedding model cache (downloaded once)
```

---

## Troubleshooting

- **First Antigravity tool call is slow or times out:** `fastembed` initializes lazily on the first tool call and may still be downloading `AllMiniLML6V2`. Run `remember-code list` once in your terminal to cache `~/.remember_code/models`, then retry.
- **Antigravity skips `recall_playbooks`:** Confirm your global rule is enabled under **Agent Panel (`...`) → Customizations → Rules**, and start a fresh chat session so the rule loads.
- **`remember-code` not found when spawned by Antigravity:** Restart Antigravity after `cargo install --path .` or set `"command"` to the full executable path in `mcp_config.json`.

---

## Roadmap & Future Vision

`remember-code` is evolving into a comprehensive procedural memory layer for modern AI-assisted development:

- [ ] **GitHub Repository Integration:** Connect directly to GitHub repositories to index repo structure, commit history, and architectural conventions—automatically grounding generated code and playbooks in real repository context.
- [ ] **Auto-Increment `usage_count` on Strong Recall Hits:** Automatically increment `usage_count` whenever `recall` returns a match below `HIT_THRESHOLD` (`distance < 1.15`) so `list` ranks playbooks by actual usage, not just edits.
- [ ] **Stack & Tag Filtering in `recall_playbooks`:** Add an optional `stack` parameter (e.g., `"rust"`, `"nextjs"`) to scope semantic search results as playbook libraries grow.
- [ ] **Auto-Scanning Project Context:** Automatically detect `package.json`, `Cargo.toml`, `pyproject.toml`, and directory trees so you don't need to pass `-f` flags manually.
- [ ] **Team Playbook Sharing:** Export and import portable `.json` playbook packs (with optional sync) so engineering teams can share a unified, evolving memory bank.
- [ ] **Codebase Hygiene & MCP Integration Tests:** Clean up remaining unused imports/constants (`cargo fix --lib -p remember-code` and `src/main.rs`) and add automated JSON-RPC tests for `remember-code mcp`.

---

## License

MIT