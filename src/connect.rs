use anyhow::{Context, Result, bail};
use clap::ValueEnum;
use serde_json::{Map, Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const SERVER_NAME: &str = "remember-code";

const MD_START_MARKER: &str = "<!-- remember-code:start -->";
const MD_END_MARKER: &str = "<!-- remember-code:end -->";
const AGENT_INSTRUCTIONS_BODY: &str = r#"## Memory & Token Savings (`remember-code`)
- **Recall first:** Before running broad file searches (`Glob`/`Grep`) or reading multiple files, call `recall_playbooks` (with `stack` or `repo` filters when known).
- **Trust hits, fall back on misses:** When a playbook matches, follow its template and gotchas directly and only open files you need to edit. On a miss, inspect the codebase normally.
- **Keep memory high-signal:** After fixing a non-trivial bug or establishing a reusable pattern, briefly offer to store a concise, secret-free playbook via `save_playbook` (or refine an existing match with `update_playbook`)."#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum McpClient {
    Antigravity,
    ClaudeCode,
    #[value(alias = "github-copilot")]
    Copilot,
    Cursor,
    Claude,
    Windsurf,
}

impl McpClient {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Antigravity => "Google Antigravity",
            Self::ClaudeCode => "Claude Code",
            Self::Copilot => "GitHub Copilot",
            Self::Cursor => "Cursor",
            Self::Claude => "Claude Desktop",
            Self::Windsurf => "Windsurf",
        }
    }

    pub fn reload_hint(self) -> &'static str {
        match self {
            Self::Antigravity => {
                "Click Refresh in Antigravity's MCP Servers menu (or run /mcp in CLI)."
            }
            Self::ClaudeCode => {
                "Run `claude mcp list` to verify, or `/mcp` inside a Claude Code session."
            }
            Self::Copilot => {
                "Open VS Code Command Palette → `Chat: Open Customizations` → MCP Servers, or run `copilot mcp list` in Copilot CLI."
            }
            Self::Cursor => "Reload Cursor or toggle MCP Servers in Cursor Settings.",
            Self::Claude => "Restart Claude Desktop to load the server.",
            Self::Windsurf => "Click Refresh in Windsurf's MCP configuration panel.",
        }
    }

    pub fn all() -> &'static [McpClient] {
        &[
            Self::Antigravity,
            Self::ClaudeCode,
            Self::Copilot,
            Self::Cursor,
            Self::Claude,
            Self::Windsurf,
        ]
    }
}

fn copilot_home_dir() -> Result<PathBuf> {
    if let Ok(dir) = std::env::var("COPILOT_HOME")
        && !dir.trim().is_empty()
    {
        return Ok(PathBuf::from(dir));
    }
    let home = dirs::home_dir().context("Could not resolve home directory")?;
    Ok(home.join(".copilot"))
}

pub fn config_path(client: McpClient, local: bool) -> Result<PathBuf> {
    if local {
        let cwd = std::env::current_dir()?;
        return match client {
            McpClient::Antigravity => Ok(cwd.join(".agents").join("mcp_config.json")),
            McpClient::ClaudeCode | McpClient::Copilot => Ok(cwd.join(".mcp.json")),
            McpClient::Cursor => Ok(cwd.join(".cursor").join("mcp.json")),
            McpClient::Claude | McpClient::Windsurf => {
                bail!(
                    "{} does not support workspace-local MCP configs; omit --local.",
                    client.display_name()
                )
            }
        };
    }

    let home = dirs::home_dir().context("Could not resolve home directory.")?;
    match client {
        McpClient::Antigravity => Ok(home.join(".gemini").join("config").join("mcp_config.json")),
        McpClient::ClaudeCode => {
            if let Ok(dir) = std::env::var("CLAUDE_CONFIG_DIR")
                && !dir.trim().is_empty()
            {
                return Ok(PathBuf::from(dir).join(".claude.json"));
            }
            Ok(home.join(".claude.json"))
        }
        McpClient::Copilot => Ok(copilot_home_dir()?.join("mcp-config.json")),
        McpClient::Cursor => Ok(home.join(".cursor").join("mcp.json")),
        McpClient::Claude => {
            let cfg = dirs::config_dir().context("Could not resolve OS config directory")?;
            Ok(cfg.join("Claude").join("claude_desktop_config.json"))
        }
        McpClient::Windsurf => Ok(home
            .join(".codeium")
            .join("windsurf")
            .join("mcp_config.json")),
    }
}

pub fn is_client_detected(client: McpClient) -> bool {
    let Ok(path) = config_path(client, false) else {
        return false;
    };
    if path.exists() {
        return true;
    }
    match client {
        McpClient::Antigravity => dirs::home_dir()
            .map(|h| h.join(".gemini").exists())
            .unwrap_or(false),
        McpClient::ClaudeCode => {
            std::env::var("CLAUDE_CONFIG_DIR")
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false)
                || dirs::home_dir()
                    .map(|h| h.join(".claude").exists())
                    .unwrap_or(false)
        }
        McpClient::Copilot => {
            std::env::var("COPILOT_HOME")
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false)
                || copilot_home_dir().map(|d| d.exists()).unwrap_or(false)
                || has_vscode_copilot_extension()
        }
        _ => path.parent().map(Path::exists).unwrap_or(false),
    }
}

pub fn connect_client(client: McpClient, local: bool) -> Result<PathBuf> {
    let path = config_path(client, local)?;
    let exe_path =
        std::env::current_exe().context("Could not resolve remember-code executable path")?;
    let exe_str = exe_path.to_string_lossy();
    if exe_str.contains("_npx") || exe_str.contains("npm-cache") {
        static WARNED: std::sync::Once = std::sync::Once::new();
        WARNED.call_once(|| {
            eprintln!(
                "[Warning] Running `connect` via ephemeral `npx` cache ({exe_str}).\n\
                For a permanent MCP path, install globally first:\n\
                \tnpm install -g remember-code && remember-code connect"
            );
        });
    }
    connect_client_to_path(client, &path, &exe_path)?;
    Ok(path)
}

pub fn disconnect_client(client: McpClient, local: bool) -> Result<(PathBuf, bool)> {
    let path = config_path(client, local)?;
    let removed = disconnect_from_path(&path)?;
    Ok((path, removed))
}

fn server_entry(client: Option<McpClient>, exe_path: &Path) -> Value {
    let command = exe_path.to_string_lossy();
    match client {
        Some(McpClient::Copilot) => json!({
            "type": "stdio",
            "command": command,
            "args": ["mcp"],
            "tools": ["*"]
        }),
        _ => json!({
            "command": command,
            "args": ["mcp"]
        }),
    }
}

pub fn connect_client_to_path(
    client: McpClient,
    config_file: &Path,
    exe_path: &Path,
) -> Result<()> {
    write_server_entry(Some(client), config_file, exe_path)
}

pub fn connect_to_path(config_file: &Path, exe_path: &Path) -> Result<()> {
    write_server_entry(None, config_file, exe_path)
}

fn write_server_entry(
    client: Option<McpClient>,
    config_file: &Path,
    exe_path: &Path,
) -> Result<()> {
    let mut root = read_json_object(config_file)?;
    let servers = root
        .entry("mcpServers".to_string())
        .or_insert_with(|| Value::Object(Map::new()));

    if !servers.is_object() {
        *servers = Value::Object(Map::new());
    }

    let entry = server_entry(client, exe_path);

    servers
        .as_object_mut()
        .unwrap()
        .insert(SERVER_NAME.to_string(), entry);

    write_json_atomic(config_file, &Value::Object(root))
}

fn has_vscode_copilot_extension() -> bool {
    let Some(home) = dirs::home_dir() else {
        return false;
    };
    let Ok(entries) = fs::read_dir(home.join(".vscode").join("extensions")) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry
            .file_name()
            .to_str()
            .map(|name| name.to_ascii_lowercase().starts_with("github.copilot"))
            .unwrap_or(false)
    })
}

pub fn disconnect_from_path(config_file: &Path) -> Result<bool> {
    if !config_file.exists() {
        return Ok(false);
    }

    let mut root = read_json_object(config_file)?;
    let removed = root
        .get_mut("mcpServers")
        .and_then(Value::as_object_mut)
        .and_then(|map| map.remove(SERVER_NAME))
        .is_some();

    if removed {
        write_json_atomic(config_file, &Value::Object(root))?;
    }

    Ok(removed)
}

fn read_json_object(path: &Path) -> Result<Map<String, Value>> {
    if !path.exists() {
        return Ok(Map::new());
    }
    let raw =
        fs::read_to_string(path).with_context(|| format!("Failed to read {}", path.display()))?;
    if raw.trim().is_empty() {
        return Ok(Map::new());
    }
    let parsed: Value = serde_json::from_str(&raw)
        .with_context(|| format!("Invalid JSON in {}", path.display()))?;
    match parsed {
        Value::Object(map) => Ok(map),
        _ => bail!("Expected a JSON object at root of {}", path.display()),
    }
}

fn write_json_atomic(path: &Path, value: &Value) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let pretty = serde_json::to_string_pretty(value)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, format!("{pretty}\n"))
        .with_context(|| format!("Failed to write temp config {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("Failed to update {}", path.display()))?;
    Ok(())
}

pub fn instructions_path(client: McpClient, local: bool) -> Result<Option<PathBuf>> {
    match client {
        McpClient::Antigravity => {
            if local {
                return Ok(Some(std::env::current_dir()?.join("GEMINI.md")));
            }
            let home = dirs::home_dir().context("Could not resolve home directory")?;
            Ok(Some(home.join(".gemini").join("GEMINI.md")))
        }
        McpClient::ClaudeCode => {
            if local {
                return Ok(Some(std::env::current_dir()?.join("CLAUDE.md")));
            }
            if let Ok(dir) = std::env::var("CLAUDE_CONFIG_DIR")
                && !dir.trim().is_empty()
            {
                return Ok(Some(PathBuf::from(dir).join("CLAUDE.md")));
            }
            let home = dirs::home_dir().context("Could not resolve home directory")?;
            Ok(Some(home.join(".claude").join("CLAUDE.md")))
        }
        McpClient::Copilot => {
            if local {
                return Ok(Some(
                    std::env::current_dir()?
                        .join(".github")
                        .join("copilot-instructions.md"),
                ));
            }
            Ok(Some(copilot_home_dir()?.join("copilot-instructions.md")))
        }
        McpClient::Cursor | McpClient::Claude | McpClient::Windsurf => Ok(None),
    }
}

pub fn sync_client_instructions(client: McpClient, local: bool) -> Result<Option<PathBuf>> {
    let Some(path) = instructions_path(client, local)? else {
        return Ok(None);
    };
    upsert_instructions_file(&path)?;
    Ok(Some(path))
}

pub fn remove_client_instructions(client: McpClient, local: bool) -> Result<Option<PathBuf>> {
    let Some(path) = instructions_path(client, local)? else {
        return Ok(None);
    };
    if remove_instruction_from_file(&path)? {
        Ok(Some(path))
    } else {
        Ok(None)
    }
}

pub fn upsert_instructions_file(path: &Path) -> Result<()> {
    let block = format!("{MD_START_MARKER}\n{AGENT_INSTRUCTIONS_BODY}\n{MD_END_MARKER}");

    let updated = if path.exists() {
        let existing = fs::read_to_string(path)
            .with_context(|| format!("Failed to read {}", path.display()))?;

        match (existing.find(MD_START_MARKER), existing.find(MD_END_MARKER)) {
            (Some(start), Some(end)) if end >= start => {
                let after_end = end + MD_END_MARKER.len();
                let mut out = String::with_capacity(existing.len() + block.len());
                out.push_str(&existing[..start]);
                out.push_str(&block);
                out.push_str(&existing[after_end..]);
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                out
            }
            (Some(_), _) | (_, Some(_)) => {
                bail!(
                    "Found an unclosed remember-code marker in {}; fix or remove the partial marker and retry.",
                    path.display()
                );
            }
            (None, None) => {
                let trimmed = existing.trim_end();
                if trimmed.is_empty() {
                    format!("{block}\n")
                } else {
                    format!("{trimmed}\n\n{block}\n")
                }
            }
        }
    } else {
        format!("{block}\n")
    };
    write_text_atomic(path, &updated)
}

pub fn remove_instruction_from_file(path: &Path) -> Result<bool> {
    if !path.exists() {
        return Ok(false);
    }

    let existing =
        fs::read_to_string(path).with_context(|| format!("Failed to read {}", path.display()))?;

    let (Some(start), Some(end)) = (existing.find(MD_START_MARKER), existing.find(MD_END_MARKER))
    else {
        return Ok(false);
    };
    if end < start {
        return Ok(false);
    }

    let before = existing[..start].trim_end();
    let after = existing[end + MD_END_MARKER.len()..].trim_start();

    let remaining = match (before.is_empty(), after.is_empty()) {
        (true, true) => {
            fs::remove_file(path)
                .with_context(|| format!("Failed to remove empty {}", path.display()))?;
            return Ok(true);
        }
        (false, true) => format!("{before}\n"),
        (true, false) => format!("{after}\n"),
        (false, false) => format!("{before}\n\n{after}\n"),
    };

    write_text_atomic(path, &remaining)?;
    Ok(true)
}

fn write_text_atomic(path: &Path, content: &str) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let tmp = path.with_extension("md.tmp");
    fs::write(&tmp, content)
        .with_context(|| format!("Failed to write temp file {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("Failed to update {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(name: &str, ext: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("remember_code_{name}_{nanos}.{ext}"))
    }

    #[test]
    fn claude_md_upsert_is_idempotent_and_preserves_user_rules() {
        let path = temp_path("claude_rules", "md");
        fs::write(&path, "# My Custom Rules\n- Always use pnpm.\n").unwrap();

        upsert_instructions_file(&path).unwrap();
        let after_first = fs::read_to_string(&path).unwrap();
        assert!(after_first.contains("# My Custom Rules\n- Always use pnpm."));
        assert_eq!(after_first.matches(MD_START_MARKER).count(), 1);

        upsert_instructions_file(&path).unwrap();
        let after_second = fs::read_to_string(&path).unwrap();
        assert_eq!(after_first, after_second);

        assert!(remove_instruction_from_file(&path).unwrap());
        let after_remove = fs::read_to_string(&path).unwrap();
        assert_eq!(after_remove, "# My Custom Rules\n- Always use pnpm.\n");

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn claude_md_removes_file_when_only_managed_block_exists() {
        let path = temp_path("claude_only", "md");
        upsert_instructions_file(&path).unwrap();
        assert!(path.exists());

        assert!(remove_instruction_from_file(&path).unwrap());
        assert!(!path.exists());
    }

    #[test]
    fn copilot_config_writes_stdio_type_and_tools_and_preserves_other_servers() {
        let path = temp_path("copilot_mcp", "json");
        fs::write(
            &path,
            r#"{"mcpServers":{"other":{"type":"stdio","command":"other","args":[]}}}"#,
        )
        .unwrap();

        let exe = PathBuf::from("/usr/local/bin/remember-code");
        connect_client_to_path(McpClient::Copilot, &path, &exe).unwrap();

        let parsed: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(parsed["mcpServers"]["other"].is_object());
        assert_eq!(parsed["mcpServers"][SERVER_NAME]["type"], "stdio");
        assert_eq!(
            parsed["mcpServers"][SERVER_NAME]["command"],
            "/usr/local/bin/remember-code"
        );
        assert_eq!(parsed["mcpServers"][SERVER_NAME]["args"], json!(["mcp"]));
        assert_eq!(parsed["mcpServers"][SERVER_NAME]["tools"], json!(["*"]));

        assert!(disconnect_from_path(&path).unwrap());
        let after_disconnect: Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(after_disconnect["mcpServers"][SERVER_NAME].is_null());
        assert!(after_disconnect["mcpServers"]["other"].is_object());

        let _ = fs::remove_file(&path);
    }
}
