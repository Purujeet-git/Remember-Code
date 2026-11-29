use anyhow::{ Result, anyhow};
use serde::de;
use std::{ fs};
use std::path::PathBuf;
use std::io::{self,Write};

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
    Ok(app_dir()?.join("memory.db"))
}

pub fn session_path() -> Result<PathBuf> {
    Ok(app_dir()?.join("last_session.json"))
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

fn prompt_input(label: &str, default:Option<&str>) -> Result<String> {
    match default {
        Some(d) => print!("{label} [{d}]: "),
        None => print!("{label}: "),
    }
    io::stdout().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let trimmed = input.trim();

    if trimmed.is_empty() {
        Ok(default.unwrap_or("").to_string())
    }else{
        Ok(trimmed.to_string())
    }
}

pub fn env_path() -> Result<PathBuf> {
    Ok(app_dir()?.join(".env"))
}

pub fn ensure_configured() -> Result<()> {
    load_env();

    if env_path()?.exists() || std::env::var("LLM_API_KEY").is_ok() {
        return Ok(());
    }

    println!("Welcome to remember-code! Let's set up your LLM provider.\n");
    run_setup_wizard()
}
pub fn run_setup_wizard() -> Result<()> {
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

    let env_contents = format!(
        "LLM_BASE_URL={base_url}\nLLM_API_KEY={api_key}\nLLM_MODEL={model}\n"
    );

    let path = env_path()?;
    fs::write(&path, env_contents)?;
    println!("\nSaved configuration to {}\n", path.display());

    dotenvy::from_path_override(path).ok();
    Ok(())
}