use crate::agent::llm::LlmClient;
use crate::models::Playbook;
use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use std::fs;

const SESSION_FILE: &str = ".last_session.json";

#[derive(Serialize, Deserialize)]
pub struct LastSession {
    pub prompt: String,
    pub response: String,
    pub matched_playbook_id: Option<i64>,
}

#[derive(Deserialize)]
struct DistilledPlaybook {
    title: String,
    stack: String,
    summary: String,
    template_code: String,
    gotchas: Vec<String>,
}

pub fn save_last_session(
    prompt: &str,
    response: &str,
    matched_playbook_id: Option<i64>,
) -> Result<()> {
    let session = LastSession {
        prompt: prompt.to_string(),
        response: response.to_string(),
        matched_playbook_id,
    };
    let json = serde_json::to_string_pretty(&session)?;
    fs::write(crate::config::session_path()?, json)?;
    Ok(())
}




pub fn load_last_session() -> Result<LastSession> {
    let path = crate::config::session_path()?;
    let data = fs::read_to_string(path)
        .context("No recent session found. Run `remember-code ask` before `save`.")?;
    Ok(serde_json::from_str(&data)?)
}

pub async fn distill_playbook(
    llm: &LlmClient,
    session: &LastSession,
    existing: Option<&Playbook>,
) -> Result<Playbook> {
    let system_prompt = r#"You are a senior software architect maintaining a library of compact, reusable coding Playbooks.
Return ONLY valid JSON with no markdown fences or extra text, using this exact schema:
{
  "title": "Short descriptive title",
  "stack": "comma, separated, technologies",
  "summary": "1-2 sentences describing what problem this solves (used for vector search)",
  "template_code": "Compact architectural skeleton ONLY (max 30 lines, under 1200 characters). Show only the core pattern/signatures—never dump multiple full files.",
  "gotchas": ["Key pitfall or security tip 1", "Key pitfall 2"]
}"#;

    let user_prompt = match existing {
        Some(pb) => format!(
            "Update and improve this EXISTING Playbook using the new working solution. Merge any new gotchas, keep what still works, and keep template_code under 60 lines.\n\n
             EXISTING PLAYBOOK:\nTitle: {}\nStack: {}\n Summary: {}\nGotchas: {:?}\nTemplate:\n{}\n\n
             NEW REQUEST:\n{}\n\nNEW WORKING SOLUTION:\n{}",
            pb.title,pb.stack,pb.summary,pb.gotchas,pb.template_code,session.prompt,session.response
        ),
        None => format!(
            "Distill this working solution into a new Playbook.\n\nOriginal Request:\n{}\n\nWorking Solution:\n{}",
            session.prompt,session.response
        ),
    };
    let raw = llm.chat(system_prompt, &user_prompt).await?;

    let cleaned = raw
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    let parsed: DistilledPlaybook = serde_json::from_str(cleaned)
        .map_err(|e| anyhow!("Failed to parse distilled JSON: {e}\nRaw output:\n{raw}"))?;

    Ok(Playbook {
        id: existing.and_then(|pb| pb.id),
        title: parsed.title,
        stack: parsed.stack,
        summary: parsed.summary,
        template_code: parsed.template_code,
        gotchas: parsed.gotchas,
        usage_count: existing.map(|pb| pb.usage_count + 1).unwrap_or(1),
    })
}
