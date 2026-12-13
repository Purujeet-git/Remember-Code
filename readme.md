# remember-code

A local-first procedural memory engine, CLI coding assistant, and **Model Context Protocol (MCP)** server written in Rust.

`remember-code` stores distilled engineering **Playbooks** (reusable patterns, template code, and gotchas) alongside indexed **GitHub repository code chunks** in a local `sqlite-vec` vector database using local ONNX embeddings (`fastembed`)—no external vector database or cloud memory service required.

## Core Features

- **Local Semantic Memory (`sqlite-vec` + `fastembed`)**: Fast 384-dimensional local vector search stored in `~/.remember_code/memory.db` (overrideable via `REMEMBER_CODE_DB`).
- **Two-Tier Knowledge Model**:
  - **Curated Playbooks**: Distilled patterns with summaries, template code, known gotchas, and auto-tracked `usage_count` (incremented automatically on strong hits at `distance < 1.15`).
  - **Raw GitHub Code Index**: Chunked source code from your GitHub repositories for cross-project reference.
- **Scoped Recall Filtering**: Filter semantic recall by `--repo` and comma-separated `--stack` tags with alias normalization (`ts` ↔ `typescript`, `rs` ↔ `rust`, `py` ↔ `python`, `nextjs` ↔ `next.js`).
- **Auto-Scanned Project Context**: Automatically detects local stack, safe manifests (`Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, `Dockerfile`), and directory layout while skipping `.env`, secrets, and build artifacts.
- **Portable Team Playbook Packs**: Export curated playbooks to version-controlled `.json` packs (`--stack` filterable) and import them idempotently with optional `--overwrite`.
- **Stdio MCP Server**: Plug directly into MCP-compatible IDEs and AI agents (Cursor, Claude Desktop, Windsurf, Antigravity) over JSON-RPC stdio.

---

## Installation

Requires Rust (2024 edition).

```bash
git clone [https://github.com/Purujeet-git/Remember-Code.git](https://github.com/Purujeet-git/Remember-Code.git)
cd Remember-Code
cargo install --path .
```

Run the interactive setup wizard to configure your LLM provider API key and optionally index your GitHub repositories:

```bash
remember-code config
```

---

## CLI Usage

### Ask & Evolve Playbooks

```bash
# Ask using auto-scanned local project context + semantic memory recall
remember-code ask "Add JWT bearer middleware to Axum router"

# Scope recall by stack or indexed repository
remember-code ask "Add rate limiting" --stack "typescript, express"
remember-code ask "How did we structure the vector store?" --repo "Purujeet-git/Remember-Code"

# Pass explicit files or disable auto-scanning
remember-code ask "Refactor auth handler" -f src/auth.rs --no-scan

# Distill the last session into a new playbook (or evolve the matched playbook)
remember-code save
```

### Inspect Workspace Context

```bash
# Preview detected stack, manifests, and tree without spending LLM tokens
remember-code scan
remember-code scan path/to/project
```

### Manage Playbooks & GitHub Index

```bash
# List curated playbooks (ranked by usage_count) and indexed GitHub repos
remember-code list

# Import repositories from GitHub
remember-code github

# Remove a specific playbook, a single repo's chunks, or all raw code chunks
remember-code forget <id>
remember-code forget-repo owner/repo
remember-code forget-all-code
```

### Team Playbook Sharing (`.json` Packs)

```bash
# Export all curated playbooks (excludes raw [Code] chunks)
remember-code export team-playbooks.json --description "Core backend conventions"

# Export only a specific stack
remember-code export rust-pack.json --stack "rust"

# Import a shared pack (skips existing titles by default)
remember-code import team-playbooks.json

# Update existing playbooks in place while preserving local usage counts
remember-code import team-playbooks.json --overwrite
```

---

## MCP Server Integration

Start the JSON-RPC stdio server via `remember-code mcp`. Add the following entry to your MCP client configuration:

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
| `recall_playbooks` | Semantic search across playbooks and code chunks with optional `repo`, `stack`, and `top_k` filters; auto-increments `usage_count` on strong hits (`distance < 1.15`). |
| `save_playbook` | Store a new curated playbook with stack tags, template code, and gotchas. |
| `update_playbook` | Evolve an existing playbook by ID. |
| `list_playbooks` | List curated playbooks and indexed repositories. |
| `forget_playbook` | Delete a playbook by ID. |
| `list_github_repos` | List accessible GitHub repositories for indexing. |
| `index_github_repo_code` | Fetch, chunk, embed, and index a GitHub repository into local vector memory. |

---

## Architecture

```text
src/
├── main.rs            # CLI entrypoint and command orchestration
├── cli.rs             # Clap argument and subcommand definitions
├── config.rs          # Config wizard, env loading, and DB path resolution
├── context.rs         # Local manifest and directory tree scanner
├── github.rs          # GitHub API fetcher and code chunker
├── mcp.rs             # JSON-RPC 2.0 stdio MCP server
├── pack.rs            # Portable JSON playbook export/import
├── models.rs          # Shared Playbook and SearchMatch structs
├── agent/             # LLM client, session distiller, and XML file applier
└── memory/            # fastembed ONNX embedder, sqlite-vec store, and RecallFilter
tests/
└── mcp_integration.rs # End-to-end tag filter, scanner, and MCP lifecycle tests
```

---

## Development & Testing

```bash
cargo test
```

Integration tests automatically isolate state using `REMEMBER_CODE_DB` against a temporary SQLite file so your live `~/.remember_code/memory.db` is never modified.

---

## Launch Roadmap

- [x] Auto-increment `usage_count` on strong recall hits (`distance < 1.15`)
- [x] Stack & tag filtering in `recall_playbooks` and CLI `ask` with alias normalization
- [x] Auto-scanning local project context (`Cargo.toml`, `package.json`, `pyproject.toml`, directory tree)
- [x] Team playbook sharing via portable `.json` export/import packs
- [x] Codebase hygiene & automated MCP JSON-RPC integration tests