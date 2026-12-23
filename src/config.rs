use anyhow::{Result, anyhow};
use dirs::config_dir;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LargeRepoDecision {
    IncludeAllCode,
    DistillInstead,
    Skip,
}

pub fn prompt_large_repo_choice(
    repo_name: &str,
    file_count: usize,
    est_chunks: usize,
    est_secs: u64,
) -> Result<LargeRepoDecision> {
    println!("\n⚠️  Large Repository Detected: {repo_name}");
    println!(
        "  • Size & Time:    {file_count} source files (~{est_chunks} vector chunks, ~{est_secs}s)"
    );
    println!("  • Context Impact: Adds a large block of vectors to memory.db, which can use more");
    println!(
        "                    context tokens and surface repo-specific code during global recall."
    );
    println!(
        "  • Company/Team:   If this is a company or primary codebase whose conventions must be"
    );
    println!("                    followed strictly, indexing all code makes sense.");
    println!("\nHow should remember-code handle {repo_name}?");
    println!("  1) Index all code anyway       (Full direct-to-vector)");
    println!("  2) Distill 1-3 playbooks only  (Fast, minimal context footprint)");
    println!("  3) Skip this repository        (Default)");

    let choice = prompt_input("Select [1-3]", Some("3"))?;

    match choice.trim() {
        "1" | "y" | "yes" => Ok(LargeRepoDecision::IncludeAllCode),
        "2" | "d" | "distill" => Ok(LargeRepoDecision::DistillInstead),
        _ => Ok(LargeRepoDecision::Skip),
    }
}

pub fn app_dir() -> Result<PathBuf> {
    let dir = dirs::home_dir()
        .ok_or_else(|| anyhow!("Could not locate home directory"))?
        .join(".remember_code");

    if !dir.exists() {
        fs::create_dir_all(&dir)?;
    }
    Ok(dir)
}

pub fn db_path() -> Result<PathBuf> {
    if let Ok(custom) = std::env::var("REMEMBER_CODE_DB") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent)?;
            }
            return Ok(path);
        }
    }
    let target = app_dir()?.join("memory.db");
    if !target.exists()
        && let Some(legacy_dir) = config_dir()
    {
        let legacy = legacy_dir.join("memory.db");
        if legacy != target && legacy.exists() {
            fs::copy(&legacy, &target)?;
            eprintln!(
                "[remember-code] Migrated database from {} to {}",
                legacy.display(),
                target.display()
            );
        }
    }

    Ok(target)
}

pub fn session_path() -> Result<PathBuf> {
    Ok(app_dir()?.join("last_session.json"))
}

pub fn env_path() -> Result<PathBuf> {
    Ok(app_dir()?.join(".env"))
}

pub fn load_env() {
    if let Ok(dir) = app_dir() {
        let global_env = dir.join(".env");
        if global_env.exists() {
            dotenvy::from_path(global_env).ok();
        }
    }

    dotenvy::dotenv().ok();
}

/// Updates or inserts specific KEY=VALUE pairs in ~/.remember_code/.env without erasing other keys.
pub fn upsert_env_vars(entries: &[(&str, &str)]) -> Result<PathBuf> {
    let path = env_path()?;
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    if path.exists() {
        let existing = fs::read_to_string(&path)?;
        for line in existing.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }

    for (k, v) in entries {
        if v.trim().is_empty() {
            map.remove(*k);
        } else {
            map.insert((*k).to_string(), v.trim().to_string());
        }
    }

    let mut out = String::new();
    for (k, v) in &map {
        out.push_str(&format!("{k}={v}\n"));
    }

    fs::write(&path, out)?;
    dotenvy::from_path_override(&path).ok();
    Ok(path)
}

fn prompt_input(label: &str, default: Option<&str>) -> Result<String> {
    match default {
        Some(d) if !d.is_empty() => print!("{label} [{d}]:"),
        _ => print!("{label}: "),
    }
    io::stdout().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let trimmed = input.trim();

    if trimmed.is_empty() {
        Ok(default.unwrap_or("").to_string())
    } else {
        Ok(trimmed.to_string())
    }
}

pub fn prompt_repo_selection() -> Result<String> {
    prompt_input(
        "\nSelect reference repositories by number (e.g. 1,3,5), 'all', or owner/repo",
        None,
    )
}

pub fn ensure_configured() -> Result<()> {
    load_env();

    if env_path()?.exists() && std::env::var("LLM_API_KEY").is_ok() {
        return Ok(());
    }

    println!("Welcome to remember-code! Let's set up your LLM provider.\n");
    run_setup_wizard()?;
    Ok(())
}

pub fn prompt_github_setup() -> Result<(String, Option<String>)> {
    load_env();
    let existing_user = std::env::var("GITHUB_USERNAME").unwrap_or_default();
    let existing_token = std::env::var("GITHUB_TOKEN").ok();

    let username = prompt_input(
        "Github username",
        if existing_user.is_empty() {
            None
        } else {
            Some(existing_user.as_str())
        },
    )?;

    let token_hint = if existing_token.is_some() {
        "Github Personal Access Token (Enter to keep existing, or paste new)"
    } else {
        "Github Personal Access Token (optional, press Enter to skip for public repos)"
    };

    let token_input = prompt_input(token_hint, None)?;

    let final_token = if token_input.is_empty() {
        existing_token
    } else {
        Some(token_input)
    };

    let token_val = final_token.as_deref().unwrap_or("");
    let path = upsert_env_vars(&[
        ("GITHUB_USERNAME", username.trim()),
        ("GITHUB_TOKEN", token_val),
    ])?;

    println!("Saved Github settings to {}\n", path.display());
    Ok((username, final_token))
}

pub fn prompt_index_mode() -> Result<bool> {
    println!("\nHow would you like to index the selected repositores?");
    println!(
        "   1) Distilled Playbooks       (Fast - 1-3 compact architechtural summaries per repo)"
    );
    println!(
        "   2) All code Direct-to-Vector (Slow - embeds every source file chunk directly, 0 LLM tokens)"
    );
    let mode = prompt_input("Select mode [1-2]", Some("1"))?;
    Ok(mode.trim() == "2")
}

pub fn prompt_confirm_raw() -> Result<bool> {
    let confirm = prompt_input(
        "\nThis will take time. Proceed with full-code vector indexing?[y/N]",
        Some("N"),
    )?;
    Ok(matches!(
        confirm.trim().to_lowercase().as_str(),
        "y" | "yes"
    ))
}

pub fn run_setup_wizard() -> Result<bool> {
    println!("Choose your AI provider:");
    println!("  1) Groq          (fast, free tier)");
    println!("  2) OpenAI        (GPT-4o)");
    println!("  3) Google Gemini (Gemini 2.5 Flash)");
    println!("  4) Local Ollama  (100% offline, no API key)");
    println!("  5) Custom        (Any OpenAI-compatible API)");

    let choice = prompt_input("\nSelect [1-5]", Some("1"))?;

    let (provider_name, base_url, default_model, key_hint) = match choice.as_str() {
        "2" => (
            "OpenAI",
            "https://api.openai.com/v1".to_string(),
            "gpt-4o-mini",
            Some("Paste your OpenAI API Key (starts with sk-)"),
        ),
        "3" => (
            "Google Gemini",
            "https://generativelanguage.googleapis.com/v1beta/openai".to_string(),
            "gemini-2.5-flash",
            Some("Paste your Gemini API Key (from aistudio.google.com)"),
        ),
        "4" => (
            "Local Ollama",
            "http://localhost:11434/v1".to_string(),
            "qwen2.5-coder:7b",
            None,
        ),
        "5" => {
            println!("\nEnter the root API endpoint that supports /chat/completions.");
            println!("Example: https://api.together.xyz/v1 or http://localhost:1234/v1");
            let url = prompt_input("Base URL", None)?;
            ("Custom", url, "", Some("Paste your API Key"))
        }
        _ => (
            "Groq",
            "https://api.groq.com/openai/v1".to_string(),
            "openai/gpt-oss-120b",
            Some("Paste your Groq API Key (starts with gsk_)"),
        ),
    };

    println!("\nProvider: {provider_name} ({base_url})");

    let model = if default_model.is_empty() {
        prompt_input("Model name", None)?
    } else {
        prompt_input("Model name (press Enter for default)", Some(default_model))?
    };

    let api_key = match key_hint {
        Some(hint) => prompt_input(hint, None)?,
        None => "ollama".to_string(),
    };

    let path = upsert_env_vars(&[
        ("LLM_BASE_URL", &base_url),
        ("LLM_API_KEY", &api_key),
        ("LLM_MODEL", &model),
    ])?;

    println!("\nSaved configuration to {}\n", path.display());

    let connect_gh = prompt_input(
        "Connect GitHub now to import reference projects as playbooks? [y/N]",
        Some("N"),
    )?;
    Ok(matches!(connect_gh.to_lowercase().as_str(), "y" | "yes"))
}
