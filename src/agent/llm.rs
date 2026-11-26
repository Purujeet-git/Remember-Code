use anyhow::{anyhow, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::env;

#[derive(Serialize)]
struct ChatRequest {
    model:String,
    messages: Vec<Message>,
    max_tokens: u32,
}

#[derive(Serialize,Deserialize,Clone)]
pub struct Message {
    pub role: String,
    pub content: String,
}

#[derive(Deserialize)]
struct ChatResponse{
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice{
    message: Message,
}

pub struct LlmClient {
    client: Client,
    base_url:String,
    api_key:String,
    model:String,
}

impl LlmClient {
    pub fn from_env() -> Self {
        Self{
            client:Client::new(),
            base_url: env::var("LLM_BASE_URL")
                .unwrap_or_else(|_| "https://localhost:11434/v1".into()),
            api_key:env::var("LLM_API_KEY").unwrap_or_else(|_| "ollama".into()),
            model:env::var("LLM_MODEL").unwrap_or_else(|_| "qwen2.5-coder:7b".into()),
        }
    }

    pub async fn chat(&self, system_prompt:&str,user_prompt:&str) -> Result<String> {
        let url = format!("{}/chat/completions",self.base_url.trim_end_matches("/"));

        let body = ChatRequest {
            model: self.model.clone(),
            messages: vec![
                Message {role:"system".into(),content:system_prompt.into()},
                Message {role:"user".into(),content:user_prompt.into()},
            ],
            max_tokens: 4096,
        };

        let res = self 
            .client
            .post(&url)
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await?;

        if !res.status().is_success() {
            let err_text = res.text().await?;
            return Err(anyhow!("LLM API error: {err_text}"));
        }

        let parsed: ChatResponse = res.json().await?;
        parsed
            .choices
            .into_iter()
            .next()
            .map(|c| c.message.content)
            .ok_or_else(|| anyhow!("Empty response from LLM"))
    }
}