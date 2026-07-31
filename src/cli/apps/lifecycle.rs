use clap::Subcommand;

use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum LifecycleCommand {
    Redeploy {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Start {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Stop {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Scale {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[arg(long)]
        replicas: i32,
    },
    Rebuild {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Builds {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: BuildsSubCommand,
    },
    Deployments {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: DeploymentsSubCommand,
    },
    Logs {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Status {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[arg(long)]
        watch: bool,
    },
    Metrics {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[arg(long)]
        watch: bool,
    },
    Pods {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Events {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum BuildsSubCommand {
    List,
    Status {
        #[arg(long)]
        run_name: String,
    },
    Logs {
        #[arg(long)]
        run_name: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum DeploymentsSubCommand {
    List,
    Get {
        #[arg(long)]
        deployment_id: String,
    },
    Rollback {
        #[arg(long)]
        deployment_id: String,
    },
    Logs {
        #[arg(long)]
        deployment_id: String,
        #[arg(long, default_value = "build")]
        kind: String,
        #[arg(long)]
        stream: bool,
    },
}

pub async fn handle(_cmd: LifecycleCommand, _config: &Config) -> crate::error::Result<()> {
    todo!("apps lifecycle commands not yet implemented")
}
