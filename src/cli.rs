use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "remember-code",about="Local-first AI coding assistant with procedural memory")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Ask a command question (checks local playbook first)
    Ask {
        /// Your coding prompt
        prompt:String,
        #[arg(short, long = "file")]
        files:Vec<String>,
    },
    //Distill the last answer into a reusable local playbook
    Save,
    /// List all saved playbooks
    List,
    /// Delete a playbook by ID
    Forget{
        id:i64,
    },

    ///Remove all indexed raw-code chunks for a Github repository
    ForgetRepo {
        /// Repository in 'owner/repo' format or repo_name (uses GITHUB_USERNAME)
        repo: String,
    },

    Config,

    /// Remove all indexed raw-code chunks across all GitHub repositories
    ForgetAllCode,

    ///Connect github and import chosen reference repositories into playbooks
    Github {
        /// Optional GitHub username (defaults to configured GITHUB_USERNAME)
        #[arg(short,long)]
        user: Option<String>,
        /// Specific repositories to import directly (e.g. -r owner/repo1 -r owner/repo2)
        #[arg(short,long = "repo")]
        repos:Vec<String>,
        /// Index all source code files directly into vector memory (slower, no LLM distillation)
        #[arg(long)]
        raw:bool,
    },
    /// Run as a stdio MCP server (for Antigravity & MCP Server)
    Mcp,
}