use anyhow::Result;
use clap::Parser;
use remember_code::agent::applier::prompt_and_apply;
use remember_code::agent::distiller::{distill_playbook, load_last_session, save_last_session};
use remember_code::agent::llm::LlmClient;
use remember_code::cli::{Cli, Commands};
use remember_code::memory::HIT_THRESHOLD;
use remember_code::memory::MemoryEngine;
use std::fs;

async fn run_github_import(
    engine: &mut MemoryEngine,
    user_override: Option<String>,
    explicit_repos: Vec<String>,
    force_raw: bool,
) -> Result<()> {
    remember_code::config::load_env();

    let (username, token) = if let Some(u) = user_override {
        (u, std::env::var("GITHUB_TOKEN").ok())
    } else if let Ok(u) = std::env::var("GITHUB_USERNAME") {
        if u.trim().is_empty() {
            remember_code::config::prompt_github_setup()?
        } else {
            (u, std::env::var("GITHUB_TOKEN").ok())
        }
    } else {
        remember_code::config::prompt_github_setup()?
    };

    let selected_slugs: Vec<(String, String)> = if !explicit_repos.is_empty() {
        explicit_repos
            .iter()
            .map(|r| remember_code::github::parse_repo_slug(r, Some(&username)))
            .collect::<Result<Vec<_>>>()?
    } else {
        println!("Fetching repositories for @{username}...");
        let repos = remember_code::github::list_repos(Some(&username), token.as_deref()).await?;

        if repos.is_empty() {
            println!("No repositories found for @{username}.");
            return Ok(());
        }

        println!("\n Your Github Repositories:");
        for (i, repo) in repos.iter().enumerate() {
            let lang = repo.language.as_deref().unwrap_or("Unknown");
            let desc = repo.description.as_deref().unwrap_or("");
            println!(" [{:>2}] {} ({}) - {}", i + 1, repo.full_name, lang, desc);
        }

        let selection = remember_code::config::prompt_repo_selection()?;

        if selection.trim().eq_ignore_ascii_case("all") {
            repos
                .iter()
                .map(|r| remember_code::github::parse_repo_slug(&r.full_name, Some(&username)))
                .collect::<Result<Vec<_>>>()?
        } else {
            let mut chosen = Vec::new();
            for token_part in selection
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if let Ok(idx) = token_part.parse::<usize>() {
                    if idx >= 1 && idx <= repos.len() {
                        chosen.push(remember_code::github::parse_repo_slug(
                            &repos[idx - 1].full_name,
                            Some(&username),
                        )?);
                    } else {
                        eprintln!("Skipping out-of-range index: {idx}");
                    }
                } else {
                    chosen.push(remember_code::github::parse_repo_slug(
                        token_part,
                        Some(&username),
                    )?);
                }
            }
            chosen
        }
    };

    if selected_slugs.is_empty() {
        println!("No repositories selected.");
        return Ok(());
    }

    let use_raw_code = if force_raw {
        true
    } else {
        remember_code::config::prompt_index_mode()?
    };

    let mut raw_queue: Vec<remember_code::github::RepoCodePreview> = Vec::new();
    let mut distill_queue: Vec<(String, String)> = Vec::new();

    if use_raw_code {
        println!("\nScanning repository trees to estimate time and API usage...");
        let mut normal_previews = Vec::new();
        let mut large_previews = Vec::new();

        for (owner, repo_name) in &selected_slugs {
            match remember_code::github::preview_repo_code(owner, repo_name, token.as_deref()).await
            {
                Ok(p) if p.file_paths.is_empty() => {
                    println!(
                        "  - [{}] Skipping (no indexable source files).",
                        p.repo.full_name
                    );
                }
                Ok(p) if p.is_large_repo() => large_previews.push(p),
                Ok(p) => normal_previews.push(p),
                Err(e) => eprintln!("  [Error scanning {owner}/{repo_name}]: {e}"),
            }
        }

        if !normal_previews.is_empty() {
            let files: usize = normal_previews.iter().map(|p| p.file_paths.len()).sum();
            let chunks: usize = normal_previews.iter().map(|p| p.estimated_chunks).sum();
            let secs: u64 = normal_previews.iter().map(|p| p.estimated_seconds).sum();

            println!("\nStandard Repositories Ready for Direct-to-Vector:");
            println!(
                "  • {} repos | {} source files | ~{} vector chunks | ~{}s estimated",
                normal_previews.len(),
                files,
                chunks,
                secs
            );
            for p in &normal_previews {
                for w in &p.warnings {
                    println!("  • [{}] {w}", p.repo.full_name);
                }
            }

            if remember_code::config::prompt_confirm_raw()? {
                raw_queue.extend(normal_previews);
            } else {
                println!("Skipped standard repositories.");
            }
        }

        for p in large_previews {
            match remember_code::config::prompt_large_repo_choice(
                &p.repo.full_name,
                p.file_paths.len(),
                p.estimated_chunks,
                p.estimated_seconds,
            )? {
                remember_code::config::LargeRepoDecision::IncludeAllCode => {
                    raw_queue.push(p);
                }
                remember_code::config::LargeRepoDecision::DistillInstead => {
                    let slug = remember_code::github::parse_repo_slug(&p.repo.full_name, None)?;
                    distill_queue.push(slug);
                }
                remember_code::config::LargeRepoDecision::Skip => {
                    println!("Skipped {}.", p.repo.full_name);
                }
            }
        }
    } else {
        distill_queue = selected_slugs;
    }

    for preview in raw_queue {
        let repo_slug = preview.repo.full_name.clone();
        let prefix = format!("[Code] {repo_slug}:");
        let removed = engine.forget_by_prefix(&prefix)?;
        if removed > 0 {
            println!("\nReplaced {removed} previous code chunks for {repo_slug}.");
        }

        println!(
            "\nFetching & chunking {} files from {repo_slug}...",
            preview.file_paths.len()
        );
        let result =
            remember_code::github::fetch_all_repo_playbooks(&preview, token.as_deref()).await?;

        if result.rate_limited {
            eprintln!(
                "  [Warning] GitHub rate limit reached mid-run! Saving {} files fetched so far...",
                result.files_indexed
            );
        }

        println!(
            "  Embedding {} chunks into sqlite-vec (batch size 32)...",
            result.playbooks.len()
        );
        let saved = engine.save_playbooks_batch(&result.playbooks)?;
        println!(
            "  [Indexed {saved} vectors across {} files from {repo_slug} ({} skipped)]",
            result.files_indexed, result.files_skipped
        );
    }

    if !distill_queue.is_empty() {
        remember_code::config::ensure_configured()?;
        let llm = LlmClient::from_env();
        for (owner, repo_name) in distill_queue {
            println!("\nInspecting {owner}/{repo_name}...");
            let digest =
                remember_code::github::fetch_repo_digest(&owner, &repo_name, token.as_deref())
                    .await?;
            println!(
                "  Read {} files — distilling architectural playbooks...",
                digest.files.len()
            );

            let playbooks = remember_code::github::distill_repo_playbooks(&llm, &digest).await?;
            for pb in playbooks {
                let id = engine.save_playbook(&pb)?;
                println!("  [Saved Playbook #{id}] {} ({})", pb.title, pb.stack);
            }
        }
    }
    println!("\nDone! All reference playbooks are now embedded in your vector memory.");
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    // let mut engine = MemoryEngine::open("forge_memory.db")?;

    if let Commands::Mcp = cli.command {
        return remember_code::mcp::run().await;
    }

    if let Commands::Config = cli.command {
        let import_github = remember_code::config::run_setup_wizard()?;
        if import_github {
            let db_path = remember_code::config::db_path()?;
            let mut engine = MemoryEngine::open(db_path)?;
            run_github_import(&mut engine, None, Vec::new(), false).await?;
        }
        return Ok(());
    }

    if let Commands::Connect { client, local, all } = cli.command {
        let targets: Vec<remember_code::connect::McpClient> = match (client, all) {
            (Some(c), _) => vec![c],
            (None, _) => {
                let detected: Vec<_> = remember_code::connect::McpClient::all()
                    .iter()
                    .copied()
                    .filter(|&c| remember_code::connect::is_client_detected(c))
                    .collect();
                if detected.is_empty() {
                    println!("No supported MCP clients detected automatically.");
                    println!(
                        "Run `remember-code connect antigravity` (or cursor, claude-code, copilot, claude, windsurf) explicitly."
                    );
                    return Ok(());
                }
                detected
            }
        };

        for target in targets {
            let path = remember_code::connect::connect_client(target, local)?;

            println!(
                "[Connected] {} -> {}",
                target.display_name(),
                path.display()
            );

            if let Some(md_path) = remember_code::connect::sync_client_instructions(target, local)?
            {
                println!("[Instructions] Updated {}", md_path.display());
            }
            println!("  Next: {}", target.reload_hint());
        }
        return Ok(());
    }

    if let Commands::Disconnect { client, local, all } = cli.command {
        let targets: Vec<remember_code::connect::McpClient> = match (client, all) {
            (Some(c), _) => vec![c],
            (None, _) => remember_code::connect::McpClient::all().to_vec(),
        };

        let mut removed_any = false;
        for target in targets {
            if let Ok((path, true)) = remember_code::connect::disconnect_client(target, local) {
                println!(
                    "[Disconnected] {} ({})",
                    target.display_name(),
                    path.display()
                );
                removed_any = true;
            }
            if let Ok(Some(md_path)) =
                remember_code::connect::remove_client_instructions(target, local)
            {
                println!("[Instructions] Cleaned {}", md_path.display());
                removed_any = true;
            }
        }
        if !removed_any {
            println!("No remember-code MCP entries found to remove.");
        }
        return Ok(());
    }

    if let Commands::Scan { path } = cli.command {
        let ctx = match path {
            Some(p) => remember_code::context::scan_directory(std::path::Path::new(&p))?,
            None => remember_code::context::scan_current_dir()?,
        };

        if ctx.is_empty() {
            println!("No project context detected (empty or root/home directory).");
        } else {
            println!("[Project Context] {}\n", ctx.summary_line());
            println!("{}", ctx.format_for_prompt());
        }
        return Ok(());
    }

    remember_code::config::load_env();

    let db_path = remember_code::config::db_path()?;
    let mut engine = MemoryEngine::open(db_path)?;

    match cli.command {
        Commands::Config
        | Commands::Mcp
        | Commands::Scan { .. }
        | Commands::Connect { .. }
        | Commands::Disconnect { .. } => unreachable!(),
        Commands::Github { user, repos, raw } => {
            run_github_import(&mut engine, user, repos, raw).await?;
        }

        Commands::ForgetAllCode => {
            let removed = engine.forget_by_prefix("[Code] ")?;
            println!("Removed {removed} raw-code chunks across all repositories.");
        }
        Commands::Ask {
            prompt,
            files,
            stack,
            repo,
            no_scan,
        } => {
            remember_code::config::ensure_configured()?;
            let project_context = if no_scan {
                String::new()
            } else {
                let ctx = remember_code::context::scan_current_dir()?;
                if !ctx.is_empty() {
                    println!("[Project Context] {}", ctx.summary_line());
                }
                ctx.format_for_prompt()
            };

            let filter = remember_code::memory::RecallFilter { repo, stack };

            let matches = engine.recall_filtered(&prompt, 1, &filter)?;
            let llm = LlmClient::from_env();

            let file_format_rule = "\n\nFILE OUTPUT FORMAT:\n\
                When creating or editing files, wrap each complete file in exact XML tags:\n\
                <file path=\"relative/path/to/file.ext\">\n\
                // full file contents here\n\
                </file>\n\
                Only use relative paths. Output complete file contents inside each tag.";

            let (mut system_prompt, matched_id) = match matches.first() {
                Some(m) if m.distance < HIT_THRESHOLD => {
                    if let Some(id) = m.playbook.id {
                        engine.increment_usage(&[id])?;
                    }
                    println!(
                        "[Memory Hit: \"{}\" (used {}x) | distance: {:.4}]\n",
                        m.playbook.title,
                        m.playbook.usage_count + 1,
                        m.distance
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

            let mut full_prompt = if project_context.is_empty() {
                prompt.clone()
            } else {
                format!("{project_context}\n\nTask:\n{prompt}")
            };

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
            remember_code::config::ensure_configured()?;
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

        Commands::Export {
            output,
            stack,
            description,
        } => {
            let path = std::path::Path::new(&output);
            let count =
                remember_code::pack::export_pack(&engine, path, stack.as_deref(), description)?;
            println!("Exported {count} curated playbooks to {}", path.display());
        }

        Commands::Import { input, overwrite } => {
            let path = std::path::Path::new(&input);
            let stats = remember_code::pack::import_pack(&mut engine, path, overwrite)?;
            println!(
                "Import complete from {}: {} added, {} updated, {} skipped.",
                path.display(),
                stats.added,
                stats.updated,
                stats.skipped
            );
        }

        Commands::List => {
            let curated = engine.list_curated()?;
            let repos = engine.list_indexed_repos()?;

            if curated.is_empty() && repos.is_empty() {
                println!(
                    "No playbooks saved yet. Run `ask` then `save`, or `remember-code github`."
                );
            } else {
                if !curated.is_empty() {
                    println!("Curated Playbooks:");
                    for pb in curated {
                        println!(
                            "  [#{}] {} ({}) - used {}x",
                            pb.id.unwrap_or(0),
                            pb.title,
                            pb.stack,
                            pb.usage_count
                        );
                    }
                }

                if !repos.is_empty() {
                    let total_chunks: usize = repos.iter().map(|(_, c)| *c).sum();
                    println!(
                        "\nIndexed Github Repositories ({} repos, {} code vectors):",
                        repos.len(),
                        total_chunks
                    );
                    for (repo, count) in repos {
                        println!("  - {repo} ({count} chunks)");
                    }
                }
            }
        }

        Commands::Forget { id } => {
            engine.forget(id)?;
            println!("Deleted playbook #{id}");
        }

        Commands::ForgetRepo { repo } => {
            let env_user = std::env::var("GITHUB_USERNAME").ok();
            let (owner, repo_name) =
                remember_code::github::parse_repo_slug(&repo, env_user.as_deref())?;
            let slug = format!("{owner}/{repo_name}");
            let prefix = format!("[Code] {slug}:");
            let removed = engine.forget_by_prefix(&prefix)?;
            if removed == 0 {
                println!("No indexed code chunks found for {slug}.");
            } else {
                println!("Removed {removed} code chunks for {slug}.");
            }
        }
    }

    Ok(())
}
