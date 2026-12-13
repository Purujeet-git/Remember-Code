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
        /// Existing files to pass as editing context
        #[arg(short, long = "file")]
        files: Vec<String>,
        /// Scope memory recall to specific stack/tags (e.g. --stack "rust" or --stack "python, fastapi")
        #[arg(long)]
        stack: Option<String>,
        // Scope memory recall to a specific indexed Github Repository
        #[arg(long)]
        repo:Option<String>,
        /// Disable automatic scanning of local manifests and directory tree
        #[arg(long)]
        no_scan:bool,
    },
    /// Preview auto-scanned local project context (manifests, stack, and directory tree)
    Scan {
        /// Optional directory path (defaults to current working directory)
        path: Option<String>,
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
    
    /// Export curated  playbooks to a portable JSON pack for sharing
    Export {
        /// Output JSON file path (e.g. team-playbooks.json)
        #[arg(default_value = "playbooks.json")]
        output:String,
        /// Optional stack/tag filter (e.g. --stack "rust" or --stack "python, fastapi")
        #[arg(long)]
        stack:Option<String>,
        /// Optional pack description stored in the exported JSON
        #[arg(long)]
        description: Option<String>,
    },

    /// Import curated playbooks from a portable JSON pack
    Import {
        ///Path to the JSON playbook pack
        input:String,
        /// Update existing playbooks that share the same title instead of skipping them
        #[arg(long)]
        overwrite: bool,
    },
}