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

    #[arg(long, global = true, help = "Workspace ID")]
    pub workspace: Option<String>,

    #[arg(long, global = true, help = "Project ID")]
    pub project: Option<String>,

    #[arg(long, global = true, help = "Output format")]
    pub output: Option<OutputFormat>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(subcommand)]
    Config(ConfigCommand),

    #[command(subcommand)]
    Auth(cli::auth::AuthCommand),

    #[command(subcommand)]
    Workspaces(cli::workspaces::WorkspacesCommand),

    #[command(subcommand)]
    Projects(cli::projects::ProjectsCommand),

    #[command(subcommand)]
    Apps(cli::apps::AppsCommand),

    #[command(subcommand)]
    Databases(cli::databases::DatabasesCommand),

    #[command(subcommand)]
    Github(cli::github::GithubCommand),

    #[command(subcommand)]
    Gitlab(cli::gitlab::GitlabCommand),

    #[command(subcommand)]
    Billing(cli::billing::BillingCommand),

    #[command(subcommand)]
    Analytics(cli::analytics::AnalyticsCommand),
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
    if let Some(ws) = cli.workspace {
        config.workspace_id = Some(ws);
    }
    if let Some(proj) = cli.project {
        config.project_id = Some(proj);
    }

    match cli.command {
        Command::Config(cmd) => handle_config(cmd, &mut config).await?,
        Command::Auth(cmd) => {
            cli::auth::handle(cmd, &mut config).await?;
        }
        Command::Workspaces(cmd) => {
            let _client = api::client::Client::new(&config)?;
            cli::workspaces::handle(cmd).await?;
        }
        Command::Projects(cmd) => {
            let _client = api::client::Client::new(&config)?;
            cli::projects::handle(cmd).await?;
        }
        Command::Apps(cmd) => {
            let _client = api::client::Client::new(&config)?;
            cli::apps::handle(cmd).await?;
        }
        Command::Databases(cmd) => {
            let _client = api::client::Client::new(&config)?;
            cli::databases::handle(cmd).await?;
        }
        Command::Github(cmd) => {
            let _client = api::client::Client::new(&config)?;
            cli::github::handle(cmd).await?;
        }
        Command::Gitlab(cmd) => {
            let _client = api::client::Client::new(&config)?;
            cli::gitlab::handle(cmd).await?;
        }
        Command::Billing(cmd) => {
            let _client = api::client::Client::new(&config)?;
            cli::billing::handle(cmd).await?;
        }
        Command::Analytics(cmd) => {
            let _client = api::client::Client::new(&config)?;
            cli::analytics::handle(cmd).await?;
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
    }
    Ok(())
}
