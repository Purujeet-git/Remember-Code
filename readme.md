# remember-code

A local-first, system-wide AI coding assistant written in Rust with **procedural memory**.

Instead of starting from scratch on every prompt, `remember-code` distills your working solutions into compact, vector-indexed **Playbooks** stored locally on your machine. The next time you solve a similar problem in any project, it recalls your proven pattern, adapts it to your current files, and evolves the playbook over time.

---

## Why `remember-code`?

Standard AI coding assistants are stateless—you end up re-explaining your preferred architecture, auth patterns, and security gotchas in every new repo. `remember-code` builds a private, evolving engineering memory bank that lives globally in `~/.remember-code/` and gets faster and sharper the more you use it.

---

## Features

* **Local Vector Recall:** Uses `fastembed` (local ONNX `AllMiniLML6V2` embeddings) and SQLite (`rusqlite` + `sqlite-vec`) to match prompts against your saved playbooks with zero cloud vector DB required.
* **Playbook Evolution:** Running `save` after a `[Memory Hit]` updates and refines the existing playbook (merging new gotchas and incrementing usage count) instead of creating duplicates.
* **Concise Fast-Path:** On a memory hit, the LLM skips boilerplate tutorials and adapts your proven template directly.
* **Real-Time Streaming:** Streams responses token-by-token over Server-Sent Events (SSE).
* **Safe File Editing & Creation:** Parses `<file path="...">` blocks, blocks path traversal (`../`), previews `[CREATE]` / `[UPDATE]` diffs, and writes to disk only after `[y/N]` confirmation.
* **System-Wide Memory:** Stores your database, cached ONNX model, session state, and config in `~/.remember-code/` so playbooks learned in one repo are immediately available everywhere.
* **Provider Agnostic:** Built-in interactive setup wizard for **Groq**, **OpenAI**, **Google Gemini**, **Local Ollama**, or any custom OpenAI-compatible endpoint.

---

## Tech Stack

| Layer | Technology |
| :--- | :--- |
| **Language & Runtime** | Rust, Tokio |
| **Vector & Metadata Store** | SQLite (`rusqlite`) + `sqlite-vec` |
| **Local Embeddings** | `fastembed` (`AllMiniLML6V2` via ONNX Runtime) |
| **LLM Streaming** | `reqwest` + `futures-util` (SSE) |
| **CLI & Config** | `clap`, `dirs`, `dotenvy` |

---

## Installation

### Prerequisites
* [Rust toolchain](https://rustup.rs/) (`cargo` and `rustc`)

### Build & Install Globally

```bash
git clone https://github.com/Purujeet-git/remember-code.git
cd remember-code
cargo install --path . --locked
```

This installs the `remember-code` binary into your Cargo `PATH` so you can run it from any directory.

---

## Quickstart

### 1. First-Run Setup
Run any command (or `remember-code config` directly). If no configuration is found in `~/.remember-code/.env`, the interactive wizard will walk you through selecting your AI provider, model, and API key:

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

* On a **Memory Miss**, `save` distills the session into a new compact playbook.
* On a **Memory Hit**, `save` evolves the matched playbook in place with new improvements and gotchas.

### 4. Manage Your Memory Bank

```bash
# List all saved playbooks
remember-code list

# Remove a playbook by ID
remember-code forget <id>
```

---

## Storage Layout

All global state is isolated in your home directory so your project repos stay clean:

```text
~/.remember-code/
├── .env               # LLM provider, base URL, model, and API key
├── memory.db          # System-wide SQLite + sqlite-vec playbook database
├── last_session.json  # Cached last `ask` session for `save`
└── models/            # Local ONNX embedding model cache (downloaded once)
```

---

## Roadmap & Future Vision

`remember-code` is evolving from a standalone CLI into a connected procedural memory layer for modern AI-assisted development:

* **GitHub Repository Integration:** Connect directly to GitHub repositories to index repo structure, commit history, and architectural conventions—automatically grounding generated code and playbooks in real repository context.
* **Antigravity Integration:** Plug `remember-code` directly into **Antigravity** as a persistent context provider, feeding your locally distilled playbooks, stack preferences, and past solutions into Antigravity's agentic workflows so agents never repeat solved mistakes.
* **Auto-Scanning Project Context:** Automatically detect `package.json`, `Cargo.toml`, `pyproject.toml`, and directory trees so you don't need to pass `-f` flags manually.
* **Team Playbook Sharing:** Export and import portable `.json` playbook packs (with optional sync) so engineering teams can share a unified, evolving memory bank.

---

## License

MIT