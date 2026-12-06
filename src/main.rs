use anyhow::Result;
use clap::Parser;
use remember_code::agent::applier::prompt_and_apply;
use remember_code::agent::distiller::{distill_playbook, load_last_session, save_last_session};
use remember_code::agent::llm::LlmClient;
use remember_code::cli::{Cli, Commands};
use remember_code::memory::MemoryEngine;
use std::fs;

const HIT_THRESHOLD: f64 = 1.15;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    // let mut engine = MemoryEngine::open("forge_memory.db")?;

    if let Commands::Mcp = cli.command{
        return remember_code::mcp::run().await;
    }


    if let Commands::Config = cli.command {
        remember_code::config::run_setup_wizard()?;
        return Ok(());
    }

    remember_code::config::ensure_configured()?;

    let db_path = remember_code::config::db_path()?;
    let mut engine = MemoryEngine::open(db_path)?;

    match cli.command {
        Commands::Config | Commands::Mcp => unreachable!(),
        Commands::Ask { prompt, files } => {
            let matches = engine.recall(&prompt, 1)?;
            let llm = LlmClient::from_env();

            let file_format_rule = "\n\nFILE OUTPUT FORMAT:\n\
                When creating or editing files, wrap each complete file in exact XML tags:\n\
                <file path=\"relative/path/to/file.ext\">\n\
                // full file contents here\n\
                </file>\n\
                Only use relative paths. Output complete file contents inside each tag.";

            let (mut system_prompt, matched_id) = match matches.first() {
                Some(m) if m.distance < HIT_THRESHOLD => {
                    println!(
                        "[Memory Hit: \"{}\" (used {}x) | distance: {:.4}]\n",
                        m.playbook.title, m.playbook.usage_count, m.distance
                    );
                    let sys = format!(
                        "You are an expert coding assistant. Adapt this proven playbook directly to the user's request.\n\
                         RULES: Output ONLY the adapted core code and any relevant gotchas. Skip introductory fluff.\n\n\
                         Playbook: {}\nStack: {}\nTemplate:\n{}\nKnown Gotchas: {:?}",
                        m.playbook.title,
                        m.playbook.stack,
                        m.playbook.template_code,
                        m.playbook.gotchas
                    );
                    (sys, m.playbook.id)
                }
                Some(m) => {
                    println!(
                        "[Memory Miss | closest: \"{}\" at distance {:.4}]\n",
                        m.playbook.title, m.distance
                    );
                    (
                        "You are an expert coding assistant. Provide clean, concise, production-ready code.".to_string(),
                        None,
                    )
                }
                None => {
                    println!("[Memory Miss: database is empty]\n");
                    (
                        "You are an expert coding assistant. Provide clean, concise, production-ready code.".to_string(),
                        None,
                    )
                }
            };

            system_prompt.push_str(file_format_rule);

            let mut full_prompt = prompt.clone();
            if !files.is_empty() {
                full_prompt.push_str("\n\nExisting files for context:\n");
                for path in &files {
                    let content = fs::read_to_string(path)?;
                    full_prompt
                        .push_str(&format!("\n<file path=\"{path}\">\n{content}\n</file>\n"));
                }
            }

            // Always remind the model to use <file> tags
            full_prompt.push_str(
                "\n\nIMPORTANT: Wrap every file to create or update in <file path=\"relative/path.ext\">...</file> tags. Do not use markdown code fences around <file> tags."
            );

            let reply = llm.chat_stream(&system_prompt, &full_prompt).await?;
            save_last_session(&prompt, &reply, matched_id)?;

            prompt_and_apply(&reply)?;
            println!("\nTip: Run `remember-code save` to store or evolve this playbook.");
        }
        Commands::Save => {
            let session = load_last_session()?;
            let llm = LlmClient::from_env();

            match session.matched_playbook_id {
                Some(id) => {
                    let existing = engine.get(id)?;
                    println!("Evolving existing Playbook #{id}...");
                    let evolved = distill_playbook(&llm, &session, existing.as_ref()).await?;
                    engine.update_playbook(id, &evolved)?;
                    println!(
                        "Updated Playbook #{id}: \"{}\" (used {}x)",
                        evolved.title, evolved.usage_count
                    );
                }

                None => {
                    println!("Distilling last session into a new playbook...");
                    let playbook = distill_playbook(&llm, &session, None).await?;
                    let id = engine.save_playbook(&playbook)?;
                    println!(
                        "Saved Playbook #{id}: \"{}\" ({})",
                        playbook.title, playbook.stack
                    );
                }
            }
        }

        Commands::List => {
            let playbooks = engine.list()?;
            if playbooks.is_empty() {
                println!("No playbooks saved yet. Run `ask` then `save` to teach remember-code.");
            } else {
                for pb in playbooks {
                    println!("[#{}] {} ({})", pb.id.unwrap_or(0), pb.title, pb.stack);
                }
            }
        }

        Commands::Forget { id } => {
            engine.forget(id)?;
            println!("Deleted playbook #{id}");
        }
    }
    Ok(())
}
