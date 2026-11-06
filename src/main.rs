mod api;
mod cli;
mod config;
mod error;
mod models;

use clap::{Parser, Subcommand, ValueEnum};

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

    #[arg(long, global = true, help = "Auth token")]
    pub token: Option<String>,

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

    #[command(subcommand, visible_alias = "db")]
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
}

#[tokio::main]
async fn main() {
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
    if let Some(token) = cli.token {
        config.token = Some(token);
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
            let _client = api::client::Client::new(&config)?;
            cli::buckets::handle(cmd).await?;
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
    }
    Ok(())
}
