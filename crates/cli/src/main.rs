use agent_hub_core::catalog::{list_prompts, list_skill_sources};
use agent_hub_core::cli_manager::list_cli_statuses;
use agent_hub_core::discovery::scan_agents;
use agent_hub_core::drivers::hooks::list_hooks;
use agent_hub_core::drivers::mcp::list_mcp_servers;
use agent_hub_core::drivers::plugins::list_plugins;
use agent_hub_core::drivers::skills::{auto_distribute_skills, list_hub_skills};
use agent_hub_core::init_layout;
use agent_hub_core::paths::{create_snapshot, list_snapshots};
use agent_hub_core::sync::run_sync;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "agent-hub-cli", about = "Companion CLI for Agent Hub")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Detect installed AI agents, uninstalled ghosts, and unknown candidates
    Detect,
    /// List hub skills (or distribute them locally with --distribute)
    Skills {
        #[arg(long)]
        distribute: bool,
    },
    /// List MCP servers in central catalog
    Mcp,
    /// List Hooks in central catalog
    Hooks,
    /// List plugins across detected agents
    Plugins,
    /// List prompt templates
    Prompts,
    /// List subscribed Git skill sources
    Sources,
    /// Check detected agent CLIs and versions
    Cli,
    /// Run bidirectional sync with configured backend
    Sync,
    /// List or create backup snapshots
    Backup {
        #[arg(long)]
        create: bool,
    },
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let hub = match init_layout() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };

    let res: agent_hub_core::Result<String> = match cli.command {
        Commands::Detect => scan_agents(&hub).and_then(|v| Ok(serde_json::to_string_pretty(&v)?)),
        Commands::Skills { distribute } => {
            if distribute {
                auto_distribute_skills(&hub).and_then(|v| Ok(serde_json::to_string_pretty(&v)?))
            } else {
                list_hub_skills(&hub).and_then(|v| Ok(serde_json::to_string_pretty(&v)?))
            }
        }
        Commands::Mcp => list_mcp_servers(&hub).and_then(|v| Ok(serde_json::to_string_pretty(&v)?)),
        Commands::Hooks => list_hooks(&hub).and_then(|v| Ok(serde_json::to_string_pretty(&v)?)),
        Commands::Plugins => list_plugins(&hub).and_then(|v| Ok(serde_json::to_string_pretty(&v)?)),
        Commands::Prompts => list_prompts(&hub).and_then(|v| Ok(serde_json::to_string_pretty(&v)?)),
        Commands::Sources => list_skill_sources(&hub).and_then(|v| Ok(serde_json::to_string_pretty(&v)?)),
        Commands::Cli => list_cli_statuses(&hub).and_then(|v| Ok(serde_json::to_string_pretty(&v)?)),
        Commands::Sync => run_sync(&hub, None).await.and_then(|v| Ok(serde_json::to_string_pretty(&v)?)),
        Commands::Backup { create } => {
            if create {
                create_snapshot(&hub, "cli", 20).and_then(|v| Ok(serde_json::to_string_pretty(&v)?))
            } else {
                list_snapshots(&hub).and_then(|v| Ok(serde_json::to_string_pretty(&v)?))
            }
        }
    };

    match res {
        Ok(out) => println!("{out}"),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
