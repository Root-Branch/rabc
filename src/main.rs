mod api;
mod cli;
mod config;
mod error;
mod models;

use clap::{CommandFactory, Parser, Subcommand, ValueEnum};

use config::Config;
use error::Error;

#[derive(Debug, Clone, ValueEnum)]
pub enum OutputFormat {
    Json,
    Table,
}

#[derive(Debug, Parser)]
#[command(name = "rabc", version, about = "CLI client for RAB Cloud")]
pub struct Cli {
    #[arg(long, global = true, help = "API base URL")]
    pub api_url: Option<String>,

    #[arg(long, global = true, help = "Output format")]
    pub output: Option<OutputFormat>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(subcommand)]
    Config(ConfigCommand),

    #[command(flatten)]
    Auth(cli::auth::AuthCommand),

    #[command(subcommand)]
    Workspace(cli::workspaces::WorkspacesCommand),

    #[command(subcommand)]
    Project(cli::projects::ProjectsCommand),

    #[command(subcommand)]
    App(cli::apps::AppsCommand),

    #[command(subcommand)]
    Database(cli::databases::DatabasesCommand),

    #[command(subcommand)]
    Bucket(cli::buckets::BucketsCommand),
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    Show,
    SetUrl {
        url: String,
    },
    SetWorkspace {
        id: String,
    },
    SetProject {
        id: String,
    },
    /// Set the Kratos URL used for login (omit to auto-discover from the API)
    SetKratosUrl {
        url: String,
    },
}

fn main() {
    // Shell completion: `source <(COMPLETE=bash rabc)` in the user's rc
    // file. No-op unless the COMPLETE env var is set. Must run outside the
    // tokio runtime: the address completer drives its own runtime, and
    // block_on panics if called from within a runtime.
    clap_complete::CompleteEnv::with_factory(Cli::command).complete();

    tokio_main();
}

#[tokio::main]
async fn tokio_main() {
    if let Err(e) = run().await {
        eprintln!("error: {}", e);
        std::process::exit(1);
    }
}

async fn run() -> error::Result<()> {
    let cli = Cli::parse();

    let mut config = Config::load().unwrap_or_default();

    if let Some(url) = cli.api_url {
        config.api_url = url;
    }
    match cli.command {
        Command::Config(cmd) => handle_config(cmd, &mut config).await?,
        Command::Auth(cmd) => {
            cli::auth::handle(cmd, &mut config).await?;
        }
        Command::Workspace(cmd) => {
            cli::workspaces::handle(cmd, &mut config).await?;
        }
        Command::Project(cmd) => {
            cli::projects::handle(cmd, &mut config).await?;
        }
        Command::App(cmd) => {
            cli::apps::handle(cmd, &config).await?;
        }
        Command::Database(cmd) => {
            let _client = api::client::Client::new(&config)?;
            cli::databases::handle(cmd).await?;
        }
        Command::Bucket(cmd) => {
            cli::buckets::handle(cmd, &config).await?;
        }
    }

    Ok(())
}

async fn handle_config(cmd: ConfigCommand, config: &mut Config) -> error::Result<()> {
    match cmd {
        ConfigCommand::Show => {
            let path = Config::config_path();
            println!("config path: {}", path);
            println!();
            println!(
                "{}",
                serde_json::to_string_pretty(config)
                    .map_err(|e| Error::Parse(e.to_string()))?
            );
        }
        ConfigCommand::SetUrl { url } => {
            config.api_url = url;
            config.save()?;
            println!("api_url set to {}", config.api_url);
        }
        ConfigCommand::SetWorkspace { id } => {
            config.workspace_id = Some(id);
            config.save()?;
            println!(
                "workspace_id set to {}",
                config.workspace_id.as_deref().unwrap_or("none")
            );
        }
        ConfigCommand::SetProject { id } => {
            config.project_id = Some(id);
            config.save()?;
            println!(
                "project_id set to {}",
                config.project_id.as_deref().unwrap_or("none")
            );
        }
        ConfigCommand::SetKratosUrl { url } => {
            config.kratos_url = if url.is_empty() { None } else { Some(url) };
            config.save()?;
            println!(
                "kratos_url set to {}",
                config.kratos_url.as_deref().unwrap_or("auto-discover")
            );
        }
    }
    Ok(())
}
