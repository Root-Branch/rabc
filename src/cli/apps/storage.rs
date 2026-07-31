use clap::Subcommand;

use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum StorageCommand {
    Pvcs {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: PvcsSubCommand,
    },
    Energy {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    VarnishClear {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum PvcsSubCommand {
    List,
    Resize {
        #[arg(long)]
        pvc_name: String,
        #[arg(long)]
        size: String,
    },
}

pub async fn handle(_cmd: StorageCommand, _config: &Config) -> crate::error::Result<()> {
    todo!("apps storage commands not yet implemented")
}
