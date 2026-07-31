use clap::Subcommand;

use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum AppConfigCommand {
    Env {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: EnvSubCommand,
    },
    BuildEnv {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: BuildEnvSubCommand,
    },
    Domains {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: DomainsSubCommand,
    },
    AutoDeploy {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[arg(value_enum)]
        state: super::OnOff,
    },
    CheckDomain {
        #[arg(long)]
        domain: String,
    },
    CheckName {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        name: String,
    },
    WordpressConfig {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: WpConfigSubCommand,
    },
    SftpKeys {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: SftpKeysSubCommand,
    },
}

#[derive(Debug, Subcommand)]
pub enum EnvSubCommand {
    Get,
    Set {
        #[arg(long, num_args = 1..)]
        vars: Vec<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum BuildEnvSubCommand {
    Get,
    Set {
        #[arg(long, num_args = 1..)]
        vars: Vec<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum DomainsSubCommand {
    Add {
        #[arg(long)]
        domain: String,
    },
    Remove {
        #[arg(long)]
        domain: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum WpConfigSubCommand {
    Get,
    Set,
}

#[derive(Debug, Subcommand)]
pub enum SftpKeysSubCommand {
    Get,
    Set {
        #[arg(long, num_args = 1..)]
        public_keys: Vec<String>,
    },
}

pub async fn handle(_cmd: AppConfigCommand, _config: &Config) -> crate::error::Result<()> {
    todo!("apps config commands not yet implemented")
}
