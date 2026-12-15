use anyhow::{bail,Context,Result};
use clap::ValueEnum;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path,PathBuf};


const SERVER_NAME: &str = "remember-code";

#[derive(Debug,Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum McpClient {
    Antigravity,
    Cursor,
    Claude,
    Windsurf,
}

impl McpClient {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Antigravity => "Google Antigravity",
            Self::Cursor => "Cursor",
            Self::Claude => "Claude Destop",
            Self::Windsurf => "Windsurf",
        }
    }

    pub fn reload_hint(self) -> &'static str {
        match self {
            Self::Antigravity => "Click Refresh in Antigravity's MCP Servers menu (or run /mcp in CLI).",
            Self::Cursor => "Reload Cursor or toggle MCP Servers in Cursor Settings.",
            Self::Claude => "Restart Claude Desktop to load the server.",
            Self::Windsurf => "Click Refresh in Windsurf's MCP configuration panel.",
        }
    }

    pub fn all() -> &'static [McpClient] {
        &[
            Self::Antigravity,
            Self::Cursor,
            Self::Claude,
            Self::Windsurf,
        ]
    }
}

pub fn config_path(client: McpClient, local:bool) -> Result<PathBuf> {
    if local {
        let cwd = std::env::current_dir()?;
        return match client {
            McpClient::Antigravity => Ok(cwd.join(".agents").join("mcp_config.json")),
            McpClient::Cursor => Ok(cwd.join(".cursor").join("mcp.json")),
            McpClient::Claude | McpClient::Windsurf => {
                bail!("{} does not support workspace-local MCP configs; omit --local.",client.display_name())
            }
        };
    }

    let home = dirs::home_dir().context("Could not resolve home directory.")?;
    match client {
        McpClient::Antigravity => Ok(home.join(".gemini").join("config").join("mcp_config.json")),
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
    let Ok(path) = config_path(client,false) else {
        return false;
    };
    if path.exists() {
        return true;
    }
    match client{
        McpClient::Antigravity => dirs::home_dir()
            .map(|h| h.join(".gemini").exists())
            .unwrap_or(false),
        _ => path.parent().map(Path::exists).unwrap_or(false),
    }
}

pub fn connect_client(client: McpClient, local:bool) -> Result<PathBuf> {
    let path = config_path(client,local)?;
    let exe_path = std::env::current_exe().context("Could not resolve remember-code executable path")?;
    connect_to_path(&path, &exe_path)?;
    Ok(path)
}

pub fn disconnect_client(client: McpClient, local: bool) -> Result<(PathBuf,bool)> {
    let path = config_path(client, local)?;
    let removed = disconnect_from_path(&path)?;
    Ok((path, removed))
}

pub fn connect_to_path(config_file: &Path, exe_path: &Path) -> Result<()> {
    let mut root = read_json_object(config_file)?;
    let servers = root
        .entry("mcpServers".to_string())
        .or_insert_with(|| Value::Object(Map::new()));

    if !servers.is_object() {
        *servers = Value::Object(Map::new());
    }

    let entry = json!({
        "command": exe_path.to_string_lossy(),
        "args": ["mcp"]
    });

    servers
        .as_object_mut()
        .unwrap()
        .insert(SERVER_NAME.to_string(), entry);

    write_json_atomic(config_file, &Value::Object(root))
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
    let raw = fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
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
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let pretty = serde_json::to_string_pretty(value)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp,format!("{pretty}\n"))
        .with_context(|| format!("Failed to write temp config {}",tmp.display()))?;
    fs::rename(&tmp, path)
        .with_context(|| format!("Failed to update {}",path.display()))?;
    Ok(())
}