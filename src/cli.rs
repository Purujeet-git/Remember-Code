use clap::{Parser,Subcommand};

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
    Config,
    /// Run as a stdio MCP server (for Antigravity & MCP Server)
    Mcp,
}